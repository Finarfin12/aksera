//! Skills the user wrote: one Markdown file each in the `agent-skills` folder of the
//! app data folder. A skill is text for the model, never a program or a permission.
//!
//! Every function takes the folder, so tests never touch the real app data.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::skills::SKILLS;

pub const FOLDER: &str = "agent-skills";
pub const MAX_SKILLS: usize = 50;
pub const NAME_MIN: usize = 2;
pub const NAME_MAX: usize = 32;
/// Short enough that fifty summaries leave the request its room in the context.
pub const SUMMARY_MAX: usize = 120;
pub const INSTRUCTIONS_MAX: usize = 8_000;
/// Room for the longest valid skill in any script, and its header.
const FILE_MAX: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UserSkill {
    pub name: String,
    pub summary: String,
    pub instructions: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillField {
    Name,
    Summary,
    Instructions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillError {
    NameEmpty,
    NameLength,
    NameCharacters,
    /// A Windows device name, which cannot be a file name.
    NameReserved,
    NameBuiltIn,
    NameTaken,
    SummaryEmpty,
    SummaryTooLong,
    InstructionsEmpty,
    InstructionsTooLong,
    TooMany,
    /// The folder or file could not be written.
    Io(String),
}

impl SkillError {
    /// The field the message belongs under; none for a failure of the whole save.
    pub fn field(&self) -> Option<SkillField> {
        use SkillError::*;
        match self {
            NameEmpty | NameLength | NameCharacters | NameReserved | NameBuiltIn | NameTaken => Some(SkillField::Name),
            SummaryEmpty | SummaryTooLong => Some(SkillField::Summary),
            InstructionsEmpty | InstructionsTooLong => Some(SkillField::Instructions),
            TooMany | Io(_) => None,
        }
    }
}

pub fn folder(app_data_root: &Path) -> PathBuf {
    app_data_root.join(FOLDER)
}

fn check_name(name: &str) -> Result<(), SkillError> {
    if name.is_empty() {
        return Err(SkillError::NameEmpty);
    }
    if !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return Err(SkillError::NameCharacters);
    }
    if !(NAME_MIN..=NAME_MAX).contains(&name.len()) {
        return Err(SkillError::NameLength);
    }
    let numbered = |prefix: &str| name.strip_prefix(prefix).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    if matches!(name, "con" | "prn" | "aux" | "nul") || numbered("com") || numbered("lpt") {
        return Err(SkillError::NameReserved);
    }
    if SKILLS.iter().any(|s| s.slash_en[1..] == *name || s.slash_id[1..] == *name) {
        return Err(SkillError::NameBuiltIn);
    }
    Ok(())
}

/// The skill as it is stored: trimmed, with the summary on one line.
pub fn normalized(skill: &UserSkill) -> UserSkill {
    UserSkill {
        name: skill.name.trim().to_string(),
        summary: skill.summary.split_whitespace().collect::<Vec<_>>().join(" "),
        instructions: skill.instructions.replace("\r\n", "\n").trim().to_string(),
    }
}

/// Every problem of the fields themselves, at most one per field.
pub fn validate(skill: &UserSkill) -> Vec<SkillError> {
    let skill = normalized(skill);
    let mut out = Vec::new();
    if let Err(e) = check_name(&skill.name) {
        out.push(e);
    }
    if skill.summary.is_empty() {
        out.push(SkillError::SummaryEmpty);
    } else if skill.summary.chars().count() > SUMMARY_MAX {
        out.push(SkillError::SummaryTooLong);
    }
    if skill.instructions.is_empty() {
        out.push(SkillError::InstructionsEmpty);
    } else if skill.instructions.chars().count() > INSTRUCTIONS_MAX {
        out.push(SkillError::InstructionsTooLong);
    }
    out
}

fn to_file(skill: &UserSkill) -> String {
    format!("---\nname: {}\ndescription: {}\n---\n{}\n", skill.name, skill.summary, skill.instructions)
}

fn from_file(text: &str) -> Option<UserSkill> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let (header, body) = text.strip_prefix("---\n")?.split_once("\n---\n")?;
    let mut skill = UserSkill { instructions: body.to_string(), ..UserSkill::default() };
    for line in header.lines() {
        match line.split_once(':') {
            Some(("name", value)) => skill.name = value.to_string(),
            Some(("description", value)) => skill.summary = value.to_string(),
            _ => {}
        }
    }
    let skill = normalized(&skill);
    validate(&skill).is_empty().then_some(skill)
}

fn read(path: &Path) -> Option<UserSkill> {
    let mut text = String::new();
    std::fs::File::open(path).ok()?.take(FILE_MAX + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > FILE_MAX {
        return None;
    }
    let skill = from_file(&text)?;
    // The file name is always built from the name, so anything else was not saved here.
    (path.file_stem()?.to_str()? == skill.name).then_some(skill)
}

/// The usable skills, by name, and how many skill files were left out.
pub fn load(folder: &Path) -> (Vec<UserSkill>, usize) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return (Vec::new(), 0);
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    paths.sort();
    let mut skills = Vec::new();
    let mut skipped = 0;
    for path in paths {
        match read(&path) {
            Some(skill) if skills.len() < MAX_SKILLS => skills.push(skill),
            _ => skipped += 1,
        }
    }
    skills.sort_by(|a: &UserSkill, b| a.name.cmp(&b.name));
    (skills, skipped)
}

/// Writes a new skill, or replaces the one called `original`, which may be renamed.
/// The old file stays as it was unless the new one is completely written.
pub fn save(folder: &Path, skill: &UserSkill, original: Option<&str>) -> Result<(), Vec<SkillError>> {
    let skill = normalized(skill);
    let mut problems = validate(&skill);
    let path = folder.join(format!("{}.md", skill.name));
    let renamed = original != Some(skill.name.as_str());
    // A broken file of the same name is also kept, not overwritten.
    if renamed && !problems.iter().any(|e| e.field() == Some(SkillField::Name)) && path.exists() {
        problems.insert(0, SkillError::NameTaken);
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    if original.is_none() && load(folder).0.len() >= MAX_SKILLS {
        return Err(vec![SkillError::TooMany]);
    }
    let io = |e: std::io::Error| vec![SkillError::Io(e.to_string())];
    std::fs::create_dir_all(folder).map_err(io)?;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temp = folder.join(format!(".{}.tmp-{}-{}", skill.name, std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut file| {
            file.write_all(to_file(&skill).as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temp, &path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(io(e));
    }
    if renamed && let Some(old) = original {
        delete(folder, old).map_err(|e| vec![e])?;
    }
    Ok(())
}

pub fn delete(folder: &Path, name: &str) -> Result<(), SkillError> {
    // Only a valid name can become a path, so nothing outside the folder is reachable.
    check_name(name)?;
    match std::fs::remove_file(folder.join(format!("{name}.md"))) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(SkillError::Io(e.to_string())),
        _ => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) struct Folder(pub(crate) PathBuf);

    impl Folder {
        pub(crate) fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir()
                .join(format!("aksera-skill-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn skill(name: &str) -> UserSkill {
        UserSkill { name: name.into(), summary: "Same width".into(), instructions: "Set every digit to 600.".into() }
    }

    #[test]
    fn tb16_a_saved_skill_reads_back_the_same_in_any_script() {
        let dir = Folder::new();
        let written = UserSkill {
            name: "rapikan-angka".into(),
            summary: "Samakan lebar: angka, 数字, цифры".into(),
            instructions: "Baris satu.\n---\nname: palsu\n\nΔ 漢字 🙂".into(),
        };
        save(&dir.0, &written, None).unwrap();
        assert_eq!(load(&dir.0), (vec![written.clone()], 0));
        // Editing with a new name replaces the old file.
        let renamed = UserSkill { name: "angka".into(), ..written };
        save(&dir.0, &renamed, Some("rapikan-angka")).unwrap();
        assert_eq!(load(&dir.0), (vec![renamed], 0));
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
        delete(&dir.0, "angka").unwrap();
        assert_eq!(load(&dir.0), (Vec::new(), 0));
    }

    #[test]
    fn tb17_unsafe_taken_and_built_in_names_are_refused() {
        let dir = Folder::new();
        let first = |name: &str| save(&dir.0, &skill(name), None).unwrap_err()[0].clone();
        assert_eq!(first("../x"), SkillError::NameCharacters);
        assert_eq!(first("a\\b"), SkillError::NameCharacters);
        assert_eq!(first("Angka"), SkillError::NameCharacters);
        assert_eq!(first(""), SkillError::NameEmpty);
        assert_eq!(first("a"), SkillError::NameLength);
        assert_eq!(first(&"a".repeat(33)), SkillError::NameLength);
        for reserved in ["con", "nul", "com1", "lpt9"] {
            assert_eq!(first(reserved), SkillError::NameReserved, "{reserved}");
        }
        for built_in in SKILLS.iter().flat_map(|s| [&s.slash_en[1..], &s.slash_id[1..]]) {
            assert_eq!(first(built_in), SkillError::NameBuiltIn, "{built_in}");
        }
        save(&dir.0, &skill("angka"), None).unwrap();
        assert_eq!(first("angka"), SkillError::NameTaken);
        save(&dir.0, &skill("lain"), None).unwrap();
        assert_eq!(save(&dir.0, &skill("angka"), Some("lain")).unwrap_err(), [SkillError::NameTaken]);
        assert!(delete(&dir.0, "../angka").is_err());
        assert_eq!(load(&dir.0).0.len(), 2);
        let empty = validate(&UserSkill::default());
        assert_eq!(empty, [SkillError::NameEmpty, SkillError::SummaryEmpty, SkillError::InstructionsEmpty]);
    }

    #[test]
    fn tb18_broken_long_and_surplus_files_are_left_out() {
        let dir = Folder::new();
        save(&dir.0, &skill("baik"), None).unwrap();
        let long = "a".repeat(INSTRUCTIONS_MAX + 1);
        for (file, text) in [
            ("tanpa-kepala.md", "just text".to_string()),
            ("salah-nama.md", "---\nname: lain\ndescription: x\n---\nbody\n".to_string()),
            ("panjang.md", format!("---\nname: panjang\ndescription: x\n---\n{long}\n")),
            ("raksasa.md", "a".repeat(FILE_MAX as usize + 1)),
        ] {
            std::fs::write(dir.0.join(file), text).unwrap();
        }
        std::fs::write(dir.0.join("biner.md"), [0xff, 0xfe, 0x00]).unwrap();
        std::fs::write(dir.0.join("catatan.txt"), "not a skill").unwrap();
        let (skills, skipped) = load(&dir.0);
        assert_eq!((skills.len(), skipped), (1, 5));
        // A broken file keeps its place: saving over it is refused.
        assert_eq!(save(&dir.0, &skill("panjang"), None).unwrap_err(), [SkillError::NameTaken]);
        assert_eq!(validate(&UserSkill { instructions: long, ..skill("baik") }), [SkillError::InstructionsTooLong]);
        assert!(validate(&UserSkill { instructions: "é".repeat(INSTRUCTIONS_MAX), ..skill("baik") }).is_empty());

        for i in 1..MAX_SKILLS {
            save(&dir.0, &skill(&format!("s-{i:02}")), None).unwrap();
        }
        assert_eq!(save(&dir.0, &skill("lebih"), None).unwrap_err(), [SkillError::TooMany]);
        save(&dir.0, &skill("baik"), Some("baik")).unwrap();
        std::fs::write(dir.0.join("zz-manual.md"), to_file(&skill("zz-manual"))).unwrap();
        let (skills, skipped) = load(&dir.0);
        assert_eq!((skills.len(), skipped), (MAX_SKILLS, 6));
        assert!(!skills.iter().any(|s| s.name == "zz-manual"));
    }

    #[cfg(windows)]
    #[test]
    fn tb20_a_save_that_fails_leaves_the_old_file_alone() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = Folder::new();
        save(&dir.0, &skill("angka"), None).unwrap();
        let path = dir.0.join("angka.md");
        let old = std::fs::read(&path).unwrap();
        // Shared for reading only, so the rename over it fails.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        let changed = UserSkill { instructions: "New text.".into(), ..skill("angka") };
        let failed = save(&dir.0, &changed, Some("angka")).unwrap_err();
        assert!(matches!(failed[..], [SkillError::Io(_)]), "{failed:?}");
        drop(held);
        assert_eq!(std::fs::read(&path).unwrap(), old);
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1, "no temporary file is left");
    }
}
