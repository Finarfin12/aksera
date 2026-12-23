use super::*;
use crate::updater::{self, UpdateError, UpdateInfo};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum DownloadEvent {
    Progress(u64, u64),
    Done(Result<PathBuf, UpdateError>),
}

pub struct UpdateState {
    pub checking: bool,
    pub auto_mode: bool,
    pub downloading: bool,
    pub auto_checked: bool,
    pub started_at: Instant,
    pub info: Option<UpdateInfo>,
    pub error: Option<String>,
    pub progress: (u64, u64),
    pub cancel_flag: Arc<AtomicBool>,
    pub downloaded_zip: Option<PathBuf>,
    pub pending_installer: Option<PathBuf>,
    pub banner_version: Option<String>,
    pub check_rx: Option<Receiver<Result<UpdateInfo, UpdateError>>>,
    pub dl_rx: Option<Receiver<DownloadEvent>>,
}

impl Default for UpdateState {
    fn default() -> Self {
        Self {
            checking: false,
            auto_mode: false,
            downloading: false,
            auto_checked: false,
            started_at: Instant::now(),
            info: None,
            error: None,
            progress: (0, 0),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            downloaded_zip: None,
            pending_installer: None,
            banner_version: None,
            check_rx: None,
            dl_rx: None,
        }
    }
}

impl EditorApp {
    pub fn start_update_check(&mut self, auto_mode: bool) {
        if self.update.checking || self.update.downloading {
            return;
        }
        self.update.checking = true;
        self.update.auto_mode = auto_mode;
        if !auto_mode {
            self.update.error = None;
            self.update.downloaded_zip = None;
        }
        let (tx, rx) = mpsc::channel();
        self.update.check_rx = Some(rx);
        std::thread::spawn(move || {
            let res = updater::check_for_updates();
            let _ = tx.send(res);
        });
    }

    pub fn start_update_download(&mut self, info: UpdateInfo) {
        if self.update.downloading || self.update.checking {
            return;
        }
        self.update.downloading = true;
        self.update.error = None;
        self.update.downloaded_zip = None;
        self.update.progress = (0, info.asset.as_ref().map(|a| a.size).unwrap_or(0));
        self.update.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.update.cancel_flag.clone();
        let downloads_dir = updater::user_downloads_dir();
        let (tx, rx) = mpsc::channel();
        self.update.dl_rx = Some(rx);

        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let res = updater::download_and_verify(&info, &downloads_dir, &cancel, |done, total| {
                let _ = tx_prog.send(DownloadEvent::Progress(done, total));
            });
            let _ = tx.send(DownloadEvent::Done(res));
        });
    }

    pub fn auto_check_update_tick(&mut self, ctx: &egui::Context) {
        if self.update.auto_checked {
            return;
        }
        if !self.stage.settings.preferences.auto_check_update {
            return;
        }
        if self.update.started_at.elapsed() >= Duration::from_secs(3) {
            self.update.auto_checked = true;
            self.start_update_check(true);
            ctx.request_repaint();
        }
    }

    pub fn poll_update_background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.update.check_rx {
            if let Ok(res) = rx.try_recv() {
                self.update.checking = false;
                self.update.check_rx = None;
                let auto_mode = self.update.auto_mode;
                match res {
                    Ok(info) => {
                        if info.has_update {
                            self.update.banner_version = Some(info.latest_version.clone());
                        }
                        if !auto_mode || info.has_update {
                            self.update.info = Some(info);
                        }
                    }
                    Err(e) => {
                        if !auto_mode {
                            self.update.error = Some(e.user_message(text::english()).to_string());
                        }
                    }
                }
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        }

        let mut done_result: Option<Result<PathBuf, UpdateError>> = None;
        if let Some(rx) = &self.update.dl_rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    DownloadEvent::Progress(done, total) => {
                        self.update.progress = (done, total);
                    }
                    DownloadEvent::Done(res) => {
                        done_result = Some(res);
                    }
                }
            }
            if done_result.is_none() {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }

        if let Some(res) = done_result {
            self.update.downloading = false;
            self.update.dl_rx = None;
            let installed_mode = self
                .update
                .info
                .as_ref()
                .map(|i| i.installed_mode)
                .unwrap_or_else(updater::current_exe_installed_mode);
            match res {
                Ok(path) => {
                    if installed_mode {
                        if self.dirty() {
                            self.update.pending_installer = Some(path);
                        } else {
                            self.run_installer_and_close(ctx, &path);
                        }
                    } else {
                        let _ = updater::reveal_in_explorer(&path);
                        self.update.downloaded_zip = Some(path);
                    }
                }
                Err(e) => {
                    if e.kind != updater::UpdateErrorKind::Cancelled {
                        self.update.error = Some(e.user_message(text::english()).to_string());
                    }
                }
            }
            ctx.request_repaint();
        }
    }

    fn run_installer_and_close(&mut self, ctx: &egui::Context, path: &PathBuf) {
        match updater::launch_installer(path) {
            Ok(()) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(_) => {
                let _ = updater::reveal_in_explorer(path);
                self.update.error = Some(text::get("UPDATE_INSTALLER_FAILED").to_string());
            }
        }
    }

    pub fn update_install_confirm_ui(&mut self, ctx: &egui::Context) {
        let Some(installer_path) = self.update.pending_installer.clone() else {
            return;
        };
        egui::Window::new(text::CONFIRM())
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(text::get("UPDATE_SAVE_PROMPT"));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(text::SAVE()).clicked() {
                        if self.path.trim().is_empty() && !self.native_dialog(true) {
                            return;
                        }
                        let previous = self.path.clone();
                        if let Some(next) = self.stage.next_path.take() {
                            self.path = next;
                        }
                        match self.save_all() {
                            Ok(()) => {
                                self.agent_follow_save(&previous, true);
                                self.update.pending_installer = None;
                                self.run_installer_and_close(ctx, &installer_path);
                            }
                            Err(e) => {
                                self.agent_follow_save(&previous, false);
                                self.update.pending_installer = None;
                                self.fail(e);
                            }
                        }
                    }
                    if ui.button(text::get("UPDATE_DONT_SAVE")).clicked() {
                        self.update.pending_installer = None;
                        self.stage.info = stage2::Info::load(&self.document);
                        self.stage.metadata_dirty = false;
                        self.clear_recovery();
                        self.saved = self.glyph.clone();
                        for b in self.buffers.values_mut() {
                            b.saved = b.glyph.clone();
                        }
                        self.run_installer_and_close(ctx, &installer_path);
                    }
                    if ui.button(text::CANCEL()).clicked() {
                        self.update.pending_installer = None;
                    }
                });
            });
    }

    pub fn update_settings_ui(&mut self, ui: &mut egui::Ui) {
        let ver = updater::current_version();
        let installed = self
            .update
            .info
            .as_ref()
            .map(|i| i.installed_mode)
            .unwrap_or_else(updater::current_exe_installed_mode);

        ui.horizontal(|ui| {
            let ver_text = if installed {
                format!("{}: {ver}", text::get("INSTALLED_VERSION"))
            } else {
                format!("{}: {ver} · {}", text::get("INSTALLED_VERSION"), text::get("PORTABLE_MODE"))
            };
            ui.strong(ver_text);
        });
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let busy = self.update.checking || self.update.downloading;
            if ui
                .add_enabled(!busy, egui::Button::new(text::get("CHECK_UPDATES")))
                .clicked()
            {
                self.start_update_check(false);
            }
            if self.update.checking {
                ui.spinner();
                ui.label(text::get("CHECKING_UPDATES"));
            }
        });

        ui.add_space(4.0);
        ui.checkbox(
            &mut self.stage.settings.preferences.auto_check_update,
            text::get("AUTO_CHECK_UPDATE"),
        );

        if let Some(err) = &self.update.error {
            ui.add_space(8.0);
            ui.colored_label(ui.visuals().error_fg_color, err);
        }

        if let Some(info) = self.update.info.clone() {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);
            if !info.has_update {
                ui.label(text::get("UP_TO_DATE"));
            } else {
                let title = text::get("UPDATE_AVAILABLE_TITLE").replace("{ver}", &info.latest_version);
                ui.strong(title);
                if !info.release_notes.is_empty() {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("update-release-notes")
                        .max_height(130.0)
                        .show(ui, |ui| {
                            ui.label(&info.release_notes);
                        });
                }
                ui.add_space(6.0);

                if self.update.downloading {
                    let (done, total) = self.update.progress;
                    let frac = if total > 0 {
                        (done as f32 / total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let prog_txt = if total > 0 {
                        format!(
                            "{:.1} MB / {:.1} MB",
                            done as f64 / (1024.0 * 1024.0),
                            total as f64 / (1024.0 * 1024.0)
                        )
                    } else {
                        format!("{:.1} MB", done as f64 / (1024.0 * 1024.0))
                    };
                    ui.horizontal(|ui| {
                        ui.add(egui::ProgressBar::new(frac).desired_width(220.0));
                        ui.label(prog_txt);
                        if ui.button(text::CANCEL()).clicked() {
                            self.update.cancel_flag.store(true, Ordering::Relaxed);
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        if info.asset.is_some() && info.sha256_url.is_some() {
                            let btn_key = if info.installed_mode {
                                "DOWNLOAD_AND_INSTALL"
                            } else {
                                "DOWNLOAD_ZIP"
                            };
                            if ui.button(text::get(btn_key)).clicked() {
                                self.start_update_download(info.clone());
                            }
                        } else if ui.button(text::get("OPEN_RELEASE_PAGE")).clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(&info.release_url));
                        }
                        ui.hyperlink_to(text::get("VIEW_ON_GITHUB"), &info.release_url);
                    });
                }
            }
        }

        if let Some(zip_path) = &self.update.downloaded_zip {
            ui.add_space(8.0);
            ui.label(text::get("UPDATE_PORTABLE_DONE"));
            ui.small(format!(
                "{}: {}",
                text::get("UPDATE_SAVED_TO"),
                zip_path.display()
            ));
        }
    }
}
