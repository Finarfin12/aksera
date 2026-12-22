//! F5: a release package (name proposal, descriptions, specimen, notes) built from metadata
//! the font really has. Words from the AI are optional and always filtered here: no invented
//! language support, license, history or ownership; the specimen only uses available characters.

/// Facts read from the font. Nothing here is guessed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReleaseFacts {
    pub family: String,
    pub style: String,
    pub copyright: String,
    pub version: String,
    /// `None` = no license text in the font. Never guessed.
    pub license: Option<String>,
    pub glyph_count: usize,
    /// Characters that really have a glyph, sorted.
    pub chars: Vec<char>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReleasePackage {
    pub name: String,
    pub short_desc: String,
    pub long_desc: String,
    pub specimen: String,
    pub license: String,
    /// Plain-language flags: what is missing or not determined.
    pub flags: Vec<String>,
}

/// Words the AI may supply. All optional and all filtered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AiWords {
    pub name: Option<String>,
    pub short_desc: Option<String>,
    pub long_desc: Option<String>,
    pub specimen: Option<String>,
}

/// What a missing license, copyright or version reads as.
pub fn not_determined(en: bool) -> &'static str {
    if en {
        "not determined"
    } else {
        "belum ditentukan"
    }
}

fn pick(en: bool, e: &str, i: &str) -> String {
    if en { e } else { i }.to_string()
}

/// "1 glyph", "2 glyphs". Indonesian has no plural form.
fn count(en: bool, n: usize, one: &str, many: &str, id: &str) -> String {
    let word = match (en, n) {
        (false, _) => id,
        (true, 1) => one,
        (true, _) => many,
    };
    format!("{n} {word}")
}

fn glyphs(en: bool, n: usize) -> String {
    count(en, n, "glyph", "glyphs", "glyph")
}

fn characters(en: bool, n: usize) -> String {
    count(en, n, "character", "characters", "karakter")
}

const MAX_NAME: usize = 48;
const MAX_SHORT: usize = 140;
const MAX_LONG: usize = 1200;
const MAX_SPECIMEN: usize = 200;

/// Words that would claim something the font data cannot prove.
const FORBIDDEN: [&str; 14] = [
    "trademark-free",
    "trademark free",
    "free of trademark",
    "no trademark",
    "bebas merek",
    "public domain",
    "supports all languages",
    "all languages",
    "semua bahasa",
    "guaranteed",
    "licensed under",
    "ofl",
    "mit license",
    "official",
];

fn cut(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn single_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn claims_unproven(s: &str) -> bool {
    let l = s.to_lowercase();
    FORBIDDEN.iter().any(|f| {
        if f.len() <= 3 {
            l.split(|c: char| !c.is_alphanumeric()).any(|w| w == *f)
        } else {
            l.contains(f)
        }
    })
}

/// Keeps only characters the font has (plus spaces).
pub fn filter_specimen(text: &str, available: &[char]) -> String {
    let t: String = text
        .chars()
        .filter(|c| *c == ' ' || (!c.is_control() && available.contains(c)))
        .collect();
    cut(single_line(&t).as_str(), MAX_SPECIMEN)
}

/// A default specimen from the characters that exist.
pub fn default_specimen(available: &[char]) -> String {
    let has = |c: char| available.contains(&c);
    let candidates = [
        "Hamburgefonstiv 0123456789",
        "Aksera 0123456789",
        "ABC abc 123",
    ];
    for c in candidates {
        if c.chars().all(|x| x == ' ' || has(x)) {
            return c.to_string();
        }
    }
    let s: String = available
        .iter()
        .filter(|c| !c.is_control())
        .take(40)
        .collect();
    s
}

pub fn flags_for(f: &ReleaseFacts, en: bool) -> Vec<String> {
    let mut v = Vec::new();
    let mut add = |e: &str, i: &str| v.push(pick(en, e, i));
    if f.family.trim().is_empty() {
        add("Family name is missing.", "Nama keluarga belum diisi.");
    }
    if f.style.trim().is_empty() {
        add("Style name is missing.", "Nama gaya belum diisi.");
    }
    if f.copyright.trim().is_empty() {
        add("Copyright is missing.", "Hak cipta belum diisi.");
    }
    if f.version.trim().is_empty() {
        add("Version is missing.", "Versi belum diisi.");
    }
    if f.license
        .as_deref()
        .map(|l| l.trim().is_empty())
        .unwrap_or(true)
    {
        add(
            "License: not determined. Add one before publishing.",
            "Lisensi: belum ditentukan. Tambahkan sebelum dipublikasikan.",
        );
    }
    if f.glyph_count == 0 || f.chars.is_empty() {
        add(
            "Too few characters to describe the font.",
            "Karakter terlalu sedikit untuk menjelaskan font ini.",
        );
    }
    if f.family.trim().is_empty() || f.copyright.trim().is_empty() || f.chars.is_empty() {
        add(
            "Not enough metadata for a reliable package.",
            "Metadata belum cukup untuk paket yang bisa diandalkan.",
        );
    }
    add(
        "Check that the name is free to use; this tool cannot promise it is.",
        "Periksa apakah nama ini bebas dipakai; aplikasi ini tidak bisa menjaminnya.",
    );
    v
}

/// Family and style as one name, or nothing when both are missing.
fn full_name(f: &ReleaseFacts) -> String {
    single_line(&format!("{} {}", f.family, f.style))
}

fn local_long(f: &ReleaseFacts, en: bool) -> String {
    // Without a family name a lone style ("Regular") is no name for the font.
    let subject = if f.family.trim().is_empty() {
        pick(en, "This font", "Font ini")
    } else {
        full_name(f)
    };
    let (g, c) = (glyphs(en, f.glyph_count), characters(en, f.chars.len()));
    let mut s = if en {
        format!("{subject} has {g} covering {c}.")
    } else {
        format!("{subject} punya {g} yang mencakup {c}.")
    };
    if !f.version.trim().is_empty() {
        s.push_str(&format!(
            " {} {}.",
            pick(en, "Version", "Versi"),
            f.version.trim()
        ));
    }
    s
}

/// The local package, with optional filtered AI words on top.
pub fn build_package(f: &ReleaseFacts, ai: Option<&AiWords>, en: bool) -> ReleasePackage {
    let mut p = ReleasePackage {
        name: full_name(f),
        short_desc: format!(
            "{}, {}.",
            glyphs(en, f.glyph_count),
            characters(en, f.chars.len())
        ),
        long_desc: local_long(f, en),
        specimen: default_specimen(&f.chars),
        license: f
            .license
            .clone()
            .filter(|l| !l.trim().is_empty())
            .unwrap_or_else(|| not_determined(en).to_string()),
        flags: flags_for(f, en),
    };
    if let Some(a) = ai {
        let take = |s: &Option<String>, max: usize| -> Option<String> {
            let t = cut(&single_line(s.as_deref()?), max);
            if t.is_empty() || claims_unproven(&t) {
                None
            } else {
                Some(t)
            }
        };
        if let Some(n) = take(&a.name, MAX_NAME) {
            p.name = n;
        }
        if let Some(n) = take(&a.short_desc, MAX_SHORT) {
            p.short_desc = n;
        }
        if let Some(n) = take(&a.long_desc, MAX_LONG) {
            p.long_desc = n;
        }
        if let Some(sp) = a.specimen.as_deref() {
            let t = filter_specimen(sp, &f.chars);
            if t.chars().filter(|c| *c != ' ').count() >= 3 {
                p.specimen = t;
            }
        }
    }
    p
}

/// UTF-8 text of the package, ready to copy or save.
pub fn render_text(p: &ReleasePackage, f: &ReleaseFacts, en: bool) -> String {
    let known = |v: &str| -> String {
        if v.trim().is_empty() {
            not_determined(en).to_string()
        } else {
            v.trim().to_string()
        }
    };
    let l = |e: &str, i: &str| pick(en, e, i);
    let mut s = String::new();
    s.push_str(&format!("{}: {}\n", l("Name", "Nama"), p.name));
    s.push_str(&format!(
        "{}: {}\n\n",
        l("Short description", "Deskripsi singkat"),
        p.short_desc
    ));
    s.push_str(&format!(
        "{}:\n{}\n\n",
        l("Description", "Deskripsi"),
        p.long_desc
    ));
    s.push_str(&format!(
        "{}:\n{}\n\n",
        l("Specimen", "Teks contoh"),
        p.specimen
    ));
    s.push_str(&format!("{}: {}\n", l("License", "Lisensi"), p.license));
    s.push_str(&format!(
        "{}: {}\n",
        l("Copyright", "Hak cipta"),
        known(&f.copyright)
    ));
    s.push_str(&format!(
        "{}: {}\n",
        l("Version", "Versi"),
        known(&f.version)
    ));
    if !p.flags.is_empty() {
        s.push_str(&format!("\n{}:\n", l("Notes", "Catatan")));
        for fl in &p.flags {
            s.push_str(&format!("- {fl}\n"));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> ReleaseFacts {
        ReleaseFacts {
            family: "Demo".into(),
            style: "Regular".into(),
            copyright: "(c) Someone".into(),
            version: "1.0".into(),
            license: None,
            glyph_count: 5,
            chars: "ABCabc0123 ".chars().filter(|c| *c != ' ').collect(),
        }
    }

    #[test]
    fn t_f5a_unknown_license_is_not_determined() {
        let p = build_package(&facts(), None, true);
        assert_eq!(p.license, not_determined(true));
        assert!(p.flags.iter().any(|f| f.contains("not determined")));
        assert!(render_text(&p, &facts(), true).contains("License: not determined"));
    }

    #[test]
    fn t_f5a_missing_metadata_is_flagged() {
        let f = ReleaseFacts::default();
        let p = build_package(&f, None, true);
        assert!(p.flags.iter().any(|x| x.contains("Not enough metadata")));
        assert!(p.flags.iter().any(|x| x.contains("Family name")));
    }

    #[test]
    fn t_f5a_ai_claims_are_dropped_and_specimen_filtered() {
        let ai = AiWords {
            name: Some("Demo Trademark-Free".into()),
            short_desc: Some("Supports all languages".into()),
            long_desc: Some("A clean sans  for\nsigns.".into()),
            specimen: Some("ABC xyz Zebra 012".into()),
        };
        let p = build_package(&facts(), Some(&ai), true);
        assert_eq!(p.name, "Demo Regular");
        assert!(!p.short_desc.to_lowercase().contains("all languages"));
        assert_eq!(p.long_desc, "A clean sans for signs.");
        assert!(p
            .specimen
            .chars()
            .all(|c| c == ' ' || facts().chars.contains(&c)));
        assert!(p.specimen.contains("ABC"));
    }

    #[test]
    fn t_f5a_never_promises_free_name() {
        let p = build_package(&facts(), None, true);
        assert!(p.flags.iter().any(|x| x.contains("cannot promise")));
    }

    #[test]
    fn t_f5b_text_is_utf8_and_has_sections() {
        let mut f = facts();
        f.copyright = "© Dewi Çelik".into();
        let t = render_text(&build_package(&f, None, true), &f, true);
        assert!(t.contains("© Dewi Çelik"));
        assert!(String::from_utf8(t.clone().into_bytes()).is_ok());
        assert!(t.contains("Specimen:"));
    }

    #[test]
    fn t_f5d_indonesian_package_has_no_english_text() {
        let f = ReleaseFacts {
            glyph_count: 62,
            chars: ('a'..='z').collect(),
            ..Default::default()
        };
        let p = build_package(&f, None, false);
        assert_eq!(p.short_desc, "62 glyph, 26 karakter.");
        assert_eq!(p.license, "belum ditentukan");
        let txt = render_text(&p, &f, false);
        for en in [
            "not determined",
            "missing",
            "glyphs",
            "characters",
            "covering",
            "Name:",
            "License",
            "Notes",
            "Version",
            "Check that",
            "Not enough",
            "unnamed",
        ] {
            assert!(!txt.contains(en), "{en:?} in {txt}");
        }
        // Same checks in both languages, only the words differ.
        assert_eq!(p.flags.len(), build_package(&f, None, true).flags.len());
        assert!(p.flags.iter().all(|x| !flags_for(&f, true).contains(x)));
    }

    #[test]
    fn t_f5d_missing_names_never_read_unnamed() {
        let mut f = ReleaseFacts {
            glyph_count: 1,
            chars: vec!['A'],
            ..Default::default()
        };
        let p = build_package(&f, None, true);
        assert_eq!(p.name, "");
        assert_eq!(p.long_desc, "This font has 1 glyph covering 1 character.");
        assert_eq!(p.short_desc, "1 glyph, 1 character.");
        f.style = "Regular".into();
        assert!(build_package(&f, None, false)
            .long_desc
            .starts_with("Font ini punya"));
        f.family = "Demo".into();
        f.style.clear();
        assert!(build_package(&f, None, true)
            .long_desc
            .starts_with("Demo has"));
    }
}
