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

pub const NOT_DETERMINED: &str = "not determined";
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

pub fn flags_for(f: &ReleaseFacts) -> Vec<String> {
    let mut v = Vec::new();
    if f.family.trim().is_empty() {
        v.push("Family name is missing.".to_string());
    }
    if f.style.trim().is_empty() {
        v.push("Style name is missing.".to_string());
    }
    if f.copyright.trim().is_empty() {
        v.push("Copyright is missing.".to_string());
    }
    if f.version.trim().is_empty() {
        v.push("Version is missing.".to_string());
    }
    if f.license
        .as_deref()
        .map(|l| l.trim().is_empty())
        .unwrap_or(true)
    {
        v.push("License: not determined. Add one before publishing.".to_string());
    }
    if f.glyph_count == 0 || f.chars.is_empty() {
        v.push("Too few characters to describe the font.".to_string());
    }
    if f.family.trim().is_empty() || f.copyright.trim().is_empty() || f.chars.is_empty() {
        v.push("Not enough metadata for a reliable package.".to_string());
    }
    v.push("Check that the name is free to use; this tool cannot promise it is.".to_string());
    v
}

fn local_long(f: &ReleaseFacts) -> String {
    let mut s = format!(
        "{} {} has {} glyphs covering {} characters.",
        or_dash(&f.family),
        or_dash(&f.style),
        f.glyph_count,
        f.chars.len()
    );
    if !f.version.trim().is_empty() {
        s.push_str(&format!(" Version {}.", f.version.trim()));
    }
    s
}

fn or_dash(s: &str) -> &str {
    if s.trim().is_empty() {
        "(unnamed)"
    } else {
        s.trim()
    }
}

/// The local package, with optional filtered AI words on top.
pub fn build_package(f: &ReleaseFacts, ai: Option<&AiWords>) -> ReleasePackage {
    let base_name = format!("{} {}", f.family.trim(), f.style.trim())
        .trim()
        .to_string();
    let mut p = ReleasePackage {
        name: if base_name.is_empty() {
            String::new()
        } else {
            base_name
        },
        short_desc: format!("{} glyphs, {} characters.", f.glyph_count, f.chars.len()),
        long_desc: local_long(f),
        specimen: default_specimen(&f.chars),
        license: f
            .license
            .clone()
            .filter(|l| !l.trim().is_empty())
            .unwrap_or_else(|| NOT_DETERMINED.to_string()),
        flags: flags_for(f),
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
pub fn render_text(p: &ReleasePackage, f: &ReleaseFacts) -> String {
    let mut s = String::new();
    s.push_str(&format!("Name: {}\n", p.name));
    s.push_str(&format!("Short description: {}\n\n", p.short_desc));
    s.push_str(&format!("Description:\n{}\n\n", p.long_desc));
    s.push_str(&format!("Specimen:\n{}\n\n", p.specimen));
    s.push_str(&format!("License: {}\n", p.license));
    s.push_str(&format!(
        "Copyright: {}\n",
        if f.copyright.trim().is_empty() {
            NOT_DETERMINED
        } else {
            f.copyright.trim()
        }
    ));
    s.push_str(&format!(
        "Version: {}\n",
        if f.version.trim().is_empty() {
            NOT_DETERMINED
        } else {
            f.version.trim()
        }
    ));
    if !p.flags.is_empty() {
        s.push_str("\nNotes:\n");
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
        let p = build_package(&facts(), None);
        assert_eq!(p.license, NOT_DETERMINED);
        assert!(p.flags.iter().any(|f| f.contains("not determined")));
        assert!(render_text(&p, &facts()).contains("License: not determined"));
    }

    #[test]
    fn t_f5a_missing_metadata_is_flagged() {
        let f = ReleaseFacts::default();
        let p = build_package(&f, None);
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
        let p = build_package(&facts(), Some(&ai));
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
        let p = build_package(&facts(), None);
        assert!(p.flags.iter().any(|x| x.contains("cannot promise")));
    }

    #[test]
    fn t_f5b_text_is_utf8_and_has_sections() {
        let mut f = facts();
        f.copyright = "© Dewi Çelik".into();
        let t = render_text(&build_package(&f, None), &f);
        assert!(t.contains("© Dewi Çelik"));
        assert!(String::from_utf8(t.clone().into_bytes()).is_ok());
        assert!(t.contains("Specimen:"));
    }
}
