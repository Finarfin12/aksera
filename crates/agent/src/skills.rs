//! Built-in Agent skills and the `@` / `/` composer helpers. Data only: a skill is a
//! prompt template, never a program, path or shell command.

use crate::chat_agent::AgentMode;
use crate::user_skills::UserSkill;

pub struct AgentSkill {
    pub id: &'static str,
    pub slash_en: &'static str,
    pub slash_id: &'static str,
    pub title_en: &'static str,
    pub title_id: &'static str,
    pub summary_en: &'static str,
    pub summary_id: &'static str,
    pub allowed_modes: &'static [AgentMode],
    pub prompt_template: &'static str,
}

const BOTH: &[AgentMode] = &[AgentMode::Ask, AgentMode::Agent];
const AGENT_ONLY: &[AgentMode] = &[AgentMode::Agent];

pub static SKILLS: [AgentSkill; 6] = [
    AgentSkill {
        id: "quality_check",
        slash_en: "/check-quality",
        slash_id: "/cek-kualitas",
        title_en: "Quality check",
        title_id: "Cek kualitas",
        summary_en: "Run rules C1 to C9 and fix what is safe",
        summary_id: "Jalankan aturan C1 sampai C9 lalu perbaiki yang aman",
        allowed_modes: BOTH,
        prompt_template: "Run run_checks for the requested glyphs, or the whole font. In Agent mode call fix_findings only for findings marked fixable, then run run_checks again. List what still needs a human.",
    },
    AgentSkill {
        id: "spacing",
        slash_en: "/tidy-spacing",
        slash_id: "/rapikan-spasi",
        title_en: "Tidy spacing",
        title_id: "Rapikan spasi",
        summary_en: "Balance sidebearings across glyphs",
        summary_id: "Seimbangkan jarak sisi antar glyph",
        allowed_modes: BOTH,
        prompt_template: "Read spacing with get_spacing. In Agent mode use auto_space or set_spacing on the requested glyphs and explain the change briefly.",
    },
    AgentSkill {
        id: "kerning",
        slash_en: "/kern-pairs",
        slash_id: "/kerning-pasangan",
        title_en: "Pair kerning",
        title_id: "Kerning pasangan",
        summary_en: "Review and adjust common pairs",
        summary_id: "Tinjau dan atur pasangan yang umum",
        allowed_modes: BOTH,
        prompt_template: "Read get_kerning and list_groups. In Agent mode adjust only the pairs that matter with kern_to_distance or set_kerning.",
    },
    AgentSkill {
        id: "restyle",
        slash_en: "/change-style",
        slash_id: "/ubah-gaya",
        title_en: "Change style",
        title_id: "Ubah gaya",
        summary_en: "Apply a style effect to chosen glyphs",
        summary_id: "Terapkan efek gaya pada glyph pilihan",
        allowed_modes: AGENT_ONLY,
        prompt_template: "Use transform_glyphs on the requested glyphs. If the request does not say how strong, pick a small value and say which one you used.",
    },
    AgentSkill {
        id: "new_glyph",
        slash_en: "/new-glyph",
        slash_id: "/buat-glyph",
        title_en: "New glyph",
        title_id: "Buat glyph",
        summary_en: "Create or redraw a glyph in the style of the font",
        summary_id: "Buat atau gambar ulang glyph mengikuti gaya font",
        allowed_modes: AGENT_ONLY,
        prompt_template: "Read one or two related glyphs with get_glyph and get_spacing to learn the stroke weight, contrast, heights and overshoot. Use create_glyph only when the glyph does not exist, then draw it with set_glyph_contours, passing the reference glyph as match. Compare the returned stem with match.stem and redraw when they differ by more than about 10 percent. Finish with run_checks on the glyph. In flagged, ask the user to look at the shape on the canvas.",
    },
    AgentSkill {
        id: "release",
        slash_en: "/release-pack",
        slash_id: "/paket-rilis",
        title_en: "Release pack",
        title_id: "Paket rilis",
        summary_en: "Check the font is ready to export",
        summary_id: "Periksa kesiapan font sebelum ekspor",
        allowed_modes: BOTH,
        prompt_template: "Run font_info, list_glyphs and run_checks. Report what blocks an export and what is only advisable. Exporting itself is done by the user from the Export window.",
    },
];

impl AgentSkill {
    /// The command name shown in the app language. Both names always work when typed.
    pub fn slash(&self, english: bool) -> &'static str {
        if english { self.slash_en } else { self.slash_id }
    }
}

/// A built-in skill or one the user wrote.
#[derive(Clone, Copy)]
pub enum SkillRef<'a> {
    BuiltIn(&'static AgentSkill),
    User(&'a UserSkill),
}

impl<'a> SkillRef<'a> {
    pub fn slash(self, english: bool) -> String {
        match self {
            Self::BuiltIn(s) => s.slash(english).to_string(),
            Self::User(s) => format!("/{}", s.name),
        }
    }

    /// The words shown beside the command. A user skill has its summary only.
    pub fn title(self, english: bool) -> &'a str {
        match self {
            Self::BuiltIn(s) => if english { s.title_en } else { s.title_id },
            Self::User(s) => &s.summary,
        }
    }
}

/// The skill a message starts with, and the rest of the message.
pub fn split_skill<'t, 'u>(text: &'t str, user: &'u [UserSkill]) -> (Option<SkillRef<'u>>, &'t str) {
    let trimmed = text.trim();
    let (head, rest) = trimmed.split_once(char::is_whitespace).unwrap_or((trimmed, ""));
    let skill = SKILLS
        .iter()
        .find(|s| s.slash_en == head || s.slash_id == head)
        .map(SkillRef::BuiltIn)
        .or_else(|| user.iter().find(|s| head.strip_prefix('/') == Some(s.name.as_str())).map(SkillRef::User));
    match skill {
        Some(skill) => (Some(skill), rest.trim()),
        None => (None, trimmed),
    }
}

/// The `@query` or `/query` being typed at the end of the composer.
pub fn active_token(text: &str) -> Option<(char, &str)> {
    let start = text.rfind(char::is_whitespace).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let token = &text[start..];
    let mark = token.chars().next()?;
    match mark {
        '@' => Some((mark, &token[1..])),
        '/' if text[..start].trim().is_empty() => Some((mark, &token[1..])),
        _ => None,
    }
}

/// Replaces the token being typed with the chosen completion.
pub fn complete_token(text: &str, choice: &str) -> String {
    match active_token(text) {
        Some((_, query)) => format!("{}{choice} ", &text[..text.len() - query.len() - 1]),
        None => format!("{text}{choice} "),
    }
}

/// `@` suggestions: categories, kerning groups, then glyph names.
pub fn mention_candidates(query: &str, glyphs: &[String], groups: &[String], limit: usize) -> Vec<String> {
    let needle = query.to_lowercase();
    let fixed = ["uppercase", "lowercase", "digits"].iter().map(|s| s.to_string());
    let mut all: Vec<String> = glyphs.to_vec();
    // An exact, case-sensitive hit comes first, so `@a` offers "a" before "A".
    all.sort_by_key(|n| (n != query, !n.starts_with(query), n.len()));
    all.into_iter()
        .filter(|n| n.to_lowercase().starts_with(&needle))
        .take(limit.saturating_sub(2))
        .chain(fixed.filter(|s| s.starts_with(&needle)))
        .chain(groups.iter().filter(|g| g.to_lowercase().contains(&needle)).cloned())
        .take(limit)
        .map(|n| format!("@{n}"))
        .collect()
}

pub fn skill_candidates<'a>(query: &str, mode: AgentMode, user: &'a [UserSkill]) -> Vec<SkillRef<'a>> {
    let needle = query.to_lowercase();
    SKILLS
        .iter()
        .filter(|s| s.allowed_modes.contains(&mode))
        .filter(|s| {
            s.slash_en[1..].starts_with(&needle)
                || s.slash_id[1..].starts_with(&needle)
                || s.title_en.to_lowercase().contains(&needle)
                || s.title_id.to_lowercase().contains(&needle)
        })
        .map(SkillRef::BuiltIn)
        .chain(
            user.iter()
                .filter(|s| s.name.starts_with(&needle) || s.summary.to_lowercase().contains(&needle))
                .map(SkillRef::User),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id_of(skill: Option<SkillRef>) -> Option<&'static str> {
        match skill {
            Some(SkillRef::BuiltIn(s)) => Some(s.id),
            _ => None,
        }
    }

    #[test]
    fn ta05_skills_have_both_languages_unique_ids_and_no_paths() {
        let mut ids = std::collections::BTreeSet::new();
        let mut slashes = std::collections::BTreeSet::new();
        for s in &SKILLS {
            assert!(ids.insert(s.id), "duplicate {}", s.id);
            for name in [s.slash_en, s.slash_id] {
                assert!(slashes.insert(name), "duplicate {name}");
                assert_eq!(id_of(split_skill(name, &[]).0), Some(s.id));
            }
            for t in [s.title_en, s.title_id, s.summary_en, s.summary_id, s.prompt_template] {
                assert!(!t.trim().is_empty());
                for bad in ["\\", "../", "powershell", "cmd.exe", "bash ", "rm -", "http://", "https://"] {
                    assert!(!t.to_lowercase().contains(bad), "{bad} in {}", s.id);
                }
            }
            for label in [s.title_en, s.title_id, s.summary_en, s.summary_id] {
                assert!(!label.contains(['(', ')']), "parentheses in {label}");
                let low = label.to_lowercase();
                assert!(!low.contains("opsional") && !low.contains("default") && !low.contains("ufo"));
            }
        }
    }

    #[test]
    fn ta09_at_and_slash_completion() {
        let glyphs: Vec<String> = ["A", "a", "Aacute", "g", "n"].iter().map(|s| s.to_string()).collect();
        let groups = vec!["public.kern1.O".to_string()];
        assert_eq!(active_token("fix @A"), Some(('@', "A")));
        assert_eq!(active_token("/rap"), Some(('/', "rap")));
        assert_eq!(active_token("a/rap"), None);
        assert_eq!(active_token("see /rap"), None);
        assert_eq!(mention_candidates("A", &glyphs, &groups, 8)[0], "@A");
        assert!(mention_candidates("upp", &glyphs, &groups, 8).contains(&"@uppercase".to_string()));
        assert!(mention_candidates("dig", &glyphs, &groups, 8).contains(&"@digits".to_string()));
        assert!(mention_candidates("kern1", &glyphs, &groups, 8).contains(&"@public.kern1.O".to_string()));
        assert_eq!(skill_candidates("rap", AgentMode::Agent, &[])[0].slash(false), "/rapikan-spasi");
        assert_eq!(id_of(Some(skill_candidates("tidy-s", AgentMode::Agent, &[])[0])), Some("spacing"));
        assert_eq!(skill_candidates("", AgentMode::Agent, &[]).len(), 6);
        assert_eq!(skill_candidates("", AgentMode::Ask, &[]).len(), 4);
        let own = [UserSkill { name: "angka".into(), summary: "Lebar digit".into(), instructions: "x".into() }];
        assert_eq!(skill_candidates("", AgentMode::Ask, &own).len(), 5);
        assert_eq!(skill_candidates("digit", AgentMode::Ask, &own)[0].slash(true), "/angka");
        assert!(matches!(split_skill("/angka @A", &own), (Some(SkillRef::User(_)), "@A")));
        assert!(split_skill("angka @A", &own).0.is_none());
        assert_eq!(complete_token("fix @A", "@Aacute"), "fix @Aacute ");
        assert_eq!(complete_token("/rap", "/rapikan-spasi"), "/rapikan-spasi ");
        assert_eq!(id_of(split_skill("/cek-kualitas @A", &[]).0), Some("quality_check"));
        assert_eq!(split_skill("/cek-kualitas @A", &[]).1, "@A");
    }
}
