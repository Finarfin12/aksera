// T-231 and T-232: real failures must never show the term "UFO" (AC-69-1..3).
use super::*;
use std::sync::Mutex;

static LANG: Mutex<()> = Mutex::new(());

fn triangle() -> Glyph {
    let c = Contour { nodes: vec![Node::corner((0.0, 0.0).into()), Node::corner((300.0, 0.0).into()), Node::corner((150.0, 400.0).into())], closed: true };
    Glyph { contours: vec![c], width: 600.0, components: vec![], anchors: vec![] }
}

fn good_project(path: &Path) {
    let mut doc = Document::default();
    doc.font.font_info.family_name = Some("ZZTest".into());
    doc.font.font_info.style_name = Some("Regular".into());
    doc.save(path, &triangle()).unwrap();
}

/// No "UFO" word may remain once the user's own paths and the `.ufo` suffix are removed.
fn assert_clean(label: &str, msg: &str, paths: &[&Path]) {
    let mut m = msg.to_string();
    for p in paths {
        m = m.replace(&p.display().to_string(), "<path>");
    }
    let m = m.replace(".ufo", "<suffix>").to_lowercase();
    assert!(!m.contains("ufo"), "{label}: term UFO leaked: {msg}");
}

fn scenarios(root: &Path) -> Vec<(&'static str, String, Vec<PathBuf>)> {
    let _ = fs::remove_dir_all(root);
    fs::create_dir_all(root).unwrap();
    let mut out = Vec::new();
    // 1. folder missing
    let gone = root.join("ZZTest-gone.ufo");
    out.push(("missing", Document::open(&gone).err().expect("open must fail"), vec![gone]));
    // 2. empty folder
    let empty = root.join("ZZTest-empty.ufo");
    fs::create_dir_all(&empty).unwrap();
    out.push(("empty", Document::open(&empty).err().expect("open must fail"), vec![empty]));
    // 3. broken metainfo.plist
    let bad_meta = root.join("ZZTest-badmeta.ufo");
    good_project(&bad_meta);
    fs::write(bad_meta.join("metainfo.plist"), "not a plist").unwrap();
    out.push(("metainfo", Document::open(&bad_meta).err().expect("open must fail"), vec![bad_meta]));
    // 4. broken .glif
    let bad_glif = root.join("ZZTest-badglif.ufo");
    good_project(&bad_glif);
    for e in fs::read_dir(bad_glif.join("glyphs")).unwrap().flatten() {
        if e.path().extension().is_some_and(|x| x == "glif") {
            fs::write(e.path(), "<glyph").unwrap();
        }
    }
    out.push(("glif", Document::open(&bad_glif).err().expect("open must fail"), vec![bad_glif]));
    // 5. plain file named .ufo
    let plain = root.join("ZZTest-plain.ufo");
    fs::write(&plain, "x").unwrap();
    out.push(("plainfile", Document::open(&plain).err().expect("open must fail"), vec![plain]));
    // 6. recovery journal next to a broken folder
    let journal = root.join("ZZTest-journal.ufo");
    good_project(&journal);
    fs::write(journal.join("metainfo.plist"), "not a plist").unwrap();
    fs::write(
        journal.with_extension("ufo.transaction"),
        format!("{}.stage-1-1\n{}.backup-1-1", journal.display(), journal.display()),
    )
    .unwrap();
    out.push(("journal", recover_transaction(&journal).err().expect("recovery must fail"), vec![journal]));
    // 7. save into a broken folder
    let bad_save = root.join("ZZTest-badsave.ufo");
    good_project(&bad_save);
    fs::write(bad_save.join("metainfo.plist"), "not a plist").unwrap();
    let mut doc = Document::default();
    doc.font.font_info.family_name = Some("ZZTest".into());
    doc.font.font_info.style_name = Some("Regular".into());
    doc.set_model("a", &triangle()).unwrap();
    out.push(("save-broken", doc.save_project(&bad_save).err().expect("save must fail"), vec![bad_save]));
    out
}

#[test]
fn t231_library_errors_never_show_ufo_term_en_and_id() {
    let _guard = LANG.lock().unwrap_or_else(|e| e.into_inner());
    let root = std::env::temp_dir().join(format!("ZZTest-t231-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    for english in [true, false] {
        set_english(english);
        for (label, msg, paths) in scenarios(&root) {
            let refs: Vec<&Path> = paths.iter().map(|p| p.as_path()).collect();
            println!("[en={english}] {label}: {msg}");
            assert_clean(&format!("{label} en={english}"), &msg, &refs);
            if label == "missing" {
                let expected = if english {
                    "The project folder was not found. It may have been moved or deleted."
                } else {
                    "Folder proyek tidak ditemukan. Mungkin sudah dipindah atau dihapus."
                };
                assert!(msg.contains(expected), "missing folder text: {msg}");
                assert!(msg.contains(&paths[0].display().to_string()), "folder location kept: {msg}");
            }
        }
    }
    set_english(false);
    fs::remove_dir_all(&root).unwrap();
    assert!(!root.exists());
}

#[test]
fn t231_export_failure_never_shows_ufo_term() {
    let _guard = LANG.lock().unwrap_or_else(|e| e.into_inner());
    // Broken feature code makes the compiler fail for real; the failure must stay clean.
    for english in [true, false] {
        set_english(english);
        let mut doc = Document::default();
        doc.font.font_info.family_name = Some("ZZTest".into());
        doc.font.font_info.style_name = Some("Regular".into());
        doc.font.features = "feature liga { sub a by ; } liga".to_string();
        doc.set_model("a", &triangle()).unwrap();
        let msg = export::compile_document_to_ttf(&doc, None).err().expect("export must fail");
        assert!(!msg.to_lowercase().replace(".ufo", "").contains("ufo"), "export en={english}: {msg}");
    }
    set_english(false);
}
