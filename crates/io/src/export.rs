use crate::Document;
use font_editor_core::{
    Contour, Glyph, Node, Point, boolean::reverse_contour,
    check::{RuleCode, Severity, check_glyph},
    rectangle,
};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreflightSeverity {
    Error,
    Warning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreflightKind {
    MissingNotdef,
    MissingSpace,
    MissingFamilyStyle,
    MetricsClip,
    OutlineError(RuleCode),
    EmptyGlyph,
    NoUnicode,
    DanglingKerning,
}

#[derive(Clone, Debug)]
pub struct PreflightItem {
    pub severity: PreflightSeverity,
    pub kind: PreflightKind,
    pub glyph: Option<String>,
    pub fixable: bool,
    pub message_id: String,
    pub message_en: String,
}

#[derive(Clone, Debug, Default)]
pub struct PreflightReport {
    pub items: Vec<PreflightItem>,
}

impl PreflightReport {
    pub fn has_errors(&self) -> bool {
        self.items
            .iter()
            .any(|i| i.severity == PreflightSeverity::Error)
    }

    pub fn error_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.severity == PreflightSeverity::Error)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.severity == PreflightSeverity::Warning)
            .count()
    }
}

pub fn preflight_check(doc: &Document) -> PreflightReport {
    let mut items = Vec::new();
    let names = doc.names();
    let name_set: BTreeSet<&str> = names.iter().map(String::as_str).collect();

    // 1. Required .notdef
    if !name_set.contains(".notdef") {
        items.push(PreflightItem {
            severity: PreflightSeverity::Error,
            kind: PreflightKind::MissingNotdef,
            glyph: None,
            fixable: true,
            message_id: "Glyph .notdef belum ada".into(),
            message_en: "Missing .notdef glyph".into(),
        });
    }

    // 2. Required space
    let has_space = name_set.contains("space") || doc.find_char(' ').is_some();
    if !has_space {
        items.push(PreflightItem {
            severity: PreflightSeverity::Error,
            kind: PreflightKind::MissingSpace,
            glyph: None,
            fixable: true,
            message_id: "Glyph spasi belum ada".into(),
            message_en: "Missing space glyph".into(),
        });
    }

    // 3. Family & style filled
    let fam_ok = doc
        .font
        .font_info
        .family_name
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty());
    let sty_ok = doc
        .font
        .font_info
        .style_name
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty());
    if !fam_ok || !sty_ok {
        items.push(PreflightItem {
            severity: PreflightSeverity::Error,
            kind: PreflightKind::MissingFamilyStyle,
            glyph: None,
            fixable: false,
            message_id: "Nama keluarga atau gaya font belum diisi".into(),
            message_en: "Font family or style name is empty".into(),
        });
    }

    let asc = doc.font.font_info.ascender.unwrap_or(800.0);
    let desc = doc
        .font
        .font_info
        .descender
        .map(f64::from)
        .unwrap_or(-200.0);

    // 4. Per-glyph checks: metrics clip, C1-C9 errors, empty glyph warning, no unicode warning
    for name in &names {
        let Ok(model) = doc.model(name) else {
            continue;
        };
        let has_shape = !model.contours.is_empty() || !model.components.is_empty();
        let is_space = name == "space"
            || doc
                .font
                .get_glyph(name)
                .is_some_and(|g| g.codepoints.contains(' '));

        if !has_shape && name != ".notdef" && !is_space {
            items.push(PreflightItem {
                severity: PreflightSeverity::Warning,
                kind: PreflightKind::EmptyGlyph,
                glyph: Some(name.clone()),
                fixable: false,
                message_id: format!("Glyph {name} masih kosong"),
                message_en: format!("Glyph {name} is empty"),
            });
        }

        if name != ".notdef"
            && doc
                .font
                .get_glyph(name)
                .is_some_and(|g| g.codepoints.is_empty())
        {
            items.push(PreflightItem {
                severity: PreflightSeverity::Warning,
                kind: PreflightKind::NoUnicode,
                glyph: Some(name.clone()),
                fixable: false,
                message_id: format!("Glyph {name} belum memiliki Unicode"),
                message_en: format!("Glyph {name} has no Unicode"),
            });
        }

        if let Some(b) = model.bounds() {
            let (min_y, max_y) = (b.y0, b.y1);
            if max_y > asc || min_y < desc {
                items.push(PreflightItem {
                    severity: PreflightSeverity::Error,
                    kind: PreflightKind::MetricsClip,
                    glyph: Some(name.clone()),
                    fixable: false,
                    message_id: format!(
                        "Tinggi garis memotong glyph {name} ({min_y:.0}..{max_y:.0})"
                    ),
                    message_en: format!(
                        "Line metrics clip glyph {name} ({min_y:.0}..{max_y:.0})"
                    ),
                });
            }
        }

        let ignored = doc.check_ignore(name);
        for f in check_glyph(name, &model, &ignored) {
            if f.ignored || f.severity != Severity::Error {
                continue;
            }
            items.push(PreflightItem {
                severity: PreflightSeverity::Error,
                kind: PreflightKind::OutlineError(f.code),
                glyph: Some(name.clone()),
                fixable: f.fixable,
                message_id: format!("{} pada {name}", f.code.as_str()),
                message_en: format!("{} in {name}", f.code.as_str()),
            });
        }
    }

    // 5. Dangling kerning warning
    let km = doc.kerning_model();
    for (left, right) in km.pairs.keys() {
        let left_ok = left.starts_with("public.kern1.")
            && km.groups.contains_key(left)
            || name_set.contains(left.as_str());
        let right_ok = right.starts_with("public.kern2.")
            && km.groups.contains_key(right)
            || name_set.contains(right.as_str());
        if !left_ok || !right_ok {
            items.push(PreflightItem {
                severity: PreflightSeverity::Warning,
                kind: PreflightKind::DanglingKerning,
                glyph: None,
                fixable: false,
                message_id: format!("Kerning merujuk glyph tidak ada: {left} / {right}"),
                message_en: format!("Kerning references missing glyph: {left} / {right}"),
            });
        }
    }

    PreflightReport { items }
}

fn default_notdef_glyph() -> Glyph {
    let outer = rectangle(Point::new(50.0, 0.0), Point::new(450.0, 700.0));
    let mut inner = rectangle(Point::new(120.0, 70.0), Point::new(380.0, 630.0));
    reverse_contour(&mut inner);
    Glyph {
        contours: vec![outer, inner],
        width: 500.0,
        ..Default::default()
    }
}

fn default_space_glyph() -> Glyph {
    Glyph {
        contours: Vec::<Contour>::new(),
        width: 250.0,
        ..Default::default()
    }
}

/// Inserts missing `.notdef` (width 500, hollow box) and `space` (width 250).
/// Returns `true` if any glyph was added.
pub fn fix_missing_notdef_and_space(doc: &mut Document) -> bool {
    let mut changed = false;
    if doc.font.get_glyph(".notdef").is_none() {
        let g = norad::Glyph::new(".notdef");
        doc.font.layers.default_layer_mut().insert_glyph(g);
        let _ = doc.set_model(".notdef", &default_notdef_glyph());
        changed = true;
    }
    if doc.font.get_glyph("space").is_none() && doc.find_char(' ').is_none() {
        let mut g = norad::Glyph::new("space");
        g.codepoints.insert(' ');
        doc.font.layers.default_layer_mut().insert_glyph(g);
        let _ = doc.set_model("space", &default_space_glyph());
        changed = true;
    }
    let _ = Node::corner(Point::ZERO);
    changed
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportFormat {
    pub ttf: bool,
    pub woff2: bool,
}

impl Default for ExportFormat {
    fn default() -> Self {
        Self {
            ttf: true,
            woff2: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportOutput {
    pub ttf_path: Option<PathBuf>,
    pub woff2_path: Option<PathBuf>,
    pub cancelled: bool,
}

pub fn sanitize_filename_part(s: &str) -> String {
    let cleaned: String = s
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    if cleaned.is_empty() {
        "Untitled".to_string()
    } else {
        cleaned
    }
}

pub fn export_filename(family: &str, style: &str, ext: &str) -> String {
    let fam = sanitize_filename_part(family);
    let sty = sanitize_filename_part(style);
    format!("{fam}-{sty}.{ext}")
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A name part no other call in this process can get. The clock alone is not
/// enough: two threads can read the same time.
pub(crate) fn unique_suffix() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "{}-{nanos}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn make_temp_dir(prefix: &str) -> Result<TempDirGuard, String> {
    let root = std::env::temp_dir();
    fs::create_dir_all(&root).map_err(|e| format!("temp dir: {e}"))?;
    let dir = root.join(format!("{prefix}-{}", unique_suffix()));
    // `create_dir`, not `create_dir_all`: an existing folder is an error, so two
    // users of one folder can never happen silently.
    fs::create_dir(&dir).map_err(|e| format!("temp dir: {e}"))?;
    Ok(TempDirGuard(dir))
}

pub fn compile_document_to_ttf(
    doc: &Document,
    family_override: Option<&str>,
) -> Result<Vec<u8>, String> {
    let guard = make_temp_dir("aksera-export-project")?;
    let ufo_dir = guard.0.join("font.ufo");
    let mut clone = doc.clone();
    clone.detach_disk_provenance();
    if let Some(fam) = family_override {
        clone.font.font_info.family_name = Some(fam.to_string());
    }
    clone.save_project(&ufo_dir)?;
    let en = crate::text_is_english();
    let input = fontc::Input::new(&ufo_dir).map_err(|e| crate::lib_error(&e, &[&ufo_dir], en))?;
    let source = input
        .create_source(&fontc::SourceOptions::default())
        .map_err(|e| crate::lib_error(&e, &[&ufo_dir], en))?;
    fontc::generate_font(source, fontc::Options::default())
        .map_err(|e| crate::lib_error(&e, &[&ufo_dir], en))
}

pub fn encode_woff2(ttf: &[u8]) -> Result<Vec<u8>, String> {
    ttf2woff2::encode(ttf, ttf2woff2::BrotliQuality::default()).map_err(|e| e.to_string())
}

pub fn write_atomic(dest: &Path, bytes: &[u8], cancel: &AtomicBool) -> Result<bool, String> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(false);
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create export dir: {e}"))?;
    }
    let tmp_name = format!(
        ".{}.tmp-{}",
        dest.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("font"),
        std::process::id()
    );
    let tmp_path = dest.with_file_name(tmp_name);
    fs::write(&tmp_path, bytes).map_err(|e| format!("write temp export: {e}"))?;
    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_file(&tmp_path);
        return Ok(false);
    }
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    if let Err(e) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("rename export: {e}"));
    }
    Ok(true)
}

pub fn export_document(
    doc: &Document,
    out_dir: &Path,
    fmt: ExportFormat,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(f32),
) -> Result<ExportOutput, String> {
    if !fmt.ttf && !fmt.woff2 {
        return Err("No export format selected.".into());
    }
    on_progress(0.1);
    if cancel.load(Ordering::Relaxed) {
        return Ok(ExportOutput {
            ttf_path: None,
            woff2_path: None,
            cancelled: true,
        });
    }

    let ttf_bytes = compile_document_to_ttf(doc, None)?;
    on_progress(0.6);
    if cancel.load(Ordering::Relaxed) {
        return Ok(ExportOutput {
            ttf_path: None,
            woff2_path: None,
            cancelled: true,
        });
    }

    let family = doc
        .font
        .font_info
        .family_name
        .as_deref()
        .unwrap_or("Untitled");
    let style = doc
        .font
        .font_info
        .style_name
        .as_deref()
        .unwrap_or("Regular");

    let mut ttf_path = None;
    let mut woff2_path = None;

    if fmt.ttf {
        let dest = out_dir.join(export_filename(family, style, "ttf"));
        if !write_atomic(&dest, &ttf_bytes, cancel)? {
            return Ok(ExportOutput {
                ttf_path: None,
                woff2_path: None,
                cancelled: true,
            });
        }
        ttf_path = Some(dest);
    }
    on_progress(0.8);

    if fmt.woff2 {
        let woff2_bytes = encode_woff2(&ttf_bytes)?;
        if cancel.load(Ordering::Relaxed) {
            return Ok(ExportOutput {
                ttf_path,
                woff2_path: None,
                cancelled: true,
            });
        }
        let dest = out_dir.join(export_filename(family, style, "woff2"));
        if !write_atomic(&dest, &woff2_bytes, cancel)? {
            return Ok(ExportOutput {
                ttf_path,
                woff2_path: None,
                cancelled: true,
            });
        }
        woff2_path = Some(dest);
    }
    on_progress(1.0);

    Ok(ExportOutput {
        ttf_path,
        woff2_path,
        cancelled: false,
    })
}

#[cfg(test)]
mod temp_dir_tests {
    use super::*;

    #[test]
    fn folders_made_in_parallel_are_all_different() {
        let threads = 32;
        let start = std::sync::Barrier::new(threads);
        let guards: Vec<TempDirGuard> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..threads)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        (0..20)
                            .map(|_| make_temp_dir("ZZTest-aksera-unique").unwrap())
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        let paths: Vec<PathBuf> = guards.iter().map(|g| g.0.clone()).collect();
        let unique: std::collections::HashSet<_> = paths.iter().collect();
        assert_eq!(unique.len(), threads * 20);
        assert!(paths.iter().all(|p| p.is_dir()));
        drop(guards);
        assert!(paths.iter().all(|p| !p.exists()));
    }
}
