pub mod assistance;
pub mod chat_agent;
pub mod cli_models;
pub mod font_brief;
pub mod skills;
pub mod user_skills;
pub mod keyring_store;
pub mod mcp_install;
pub mod providers;
pub mod render;
pub mod review;

use font_editor_core::{
    Contour, Glyph, KerningModel, Node, Point, auto_space_bearings, kern_to_gap,
    glyph_draft::{MAX_DRAFT_POINTS, prepare_draft, typical_stem},
    check::{RuleCode, Severity, check_font_unicodes, check_glyph, fix_finding},
    style::{StyleEffect, apply_style_effect},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_GLYPHS_PER_CALL: usize = 200;
pub const MAX_KERN_PAIRS_PER_CALL: usize = 2000;
pub const MAX_CHECK_FINDINGS_PER_CALL: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PermissionLevel {
    #[default]
    Off,
    ReadOnly,
    Ask,
    AutoPro,
}

#[derive(Debug, Clone, Copy)]
pub struct ToolSpec {
    pub name: &'static str,
    pub is_write: bool,
    pub pro_only: bool,
    pub description: &'static str,
}

pub const A1_TOOLS: &[ToolSpec] = &[
    ToolSpec { name: "font_info", is_write: false, pro_only: false, description: "Read font metadata, UPM, metrics, glyph count, and completion progress." },
    ToolSpec { name: "list_glyphs", is_write: false, pro_only: false, description: "List glyphs with optional category, query, and filled filter." },
    ToolSpec { name: "get_glyph", is_write: false, pro_only: false, description: "Read glyph contours, components, anchors, width, and sidebearings." },
    ToolSpec { name: "render_glyph", is_write: false, pro_only: false, description: "Render one glyph to a PNG image (base64) or SVG path without a window." },
    ToolSpec { name: "render_text", is_write: false, pro_only: false, description: "Render preview text with current spacing and kerning to a PNG image (base64)." },
    ToolSpec { name: "get_spacing", is_write: false, pro_only: false, description: "Read left, width, and right sidebearings for up to 200 glyphs." },
    ToolSpec { name: "get_kerning", is_write: false, pro_only: false, description: "Read explicit kerning pairs and group resolutions." },
    ToolSpec { name: "list_groups", is_write: false, pro_only: false, description: "List kerning and non-kerning groups." },
    ToolSpec { name: "list_commands", is_write: false, pro_only: false, description: "List application commands marked safe for AI." },
    ToolSpec { name: "set_spacing", is_write: true, pro_only: false, description: "Set left, width, right, or center on up to 200 glyphs." },
    ToolSpec { name: "set_kerning", is_write: true, pro_only: false, description: "Set kerning values for up to 2000 pairs." },
    ToolSpec { name: "auto_space", is_write: true, pro_only: false, description: "Run automatic spacing on up to 200 glyphs." },
    ToolSpec { name: "kern_to_distance", is_write: true, pro_only: false, description: "Compute kerning to a target minimum gap for up to 2000 pairs." },
    ToolSpec { name: "set_group", is_write: true, pro_only: true, description: "Add or remove a glyph from a kerning group (Pro)." },
    ToolSpec { name: "run_command", is_write: true, pro_only: false, description: "Run an application command marked safe for AI." },
    ToolSpec { name: "run_checks", is_write: false, pro_only: false, description: "Run glyph quality checks (C1-C9) with optional glyph/code filters and cursor pagination (max 500)." },
    ToolSpec { name: "fix_findings", is_write: true, pro_only: false, description: "Auto-fix check findings (C1-C8) by finding IDs or glyphs/codes (max 200 glyphs)." },
    ToolSpec { name: "transform_glyphs", is_write: true, pro_only: false, description: "Apply a style effect (weight, slant, width, round_corners; Pro: outline, shadow, ink_trap, stroke_to_shape) to up to 200 glyphs." },
    ToolSpec { name: "create_glyph", is_write: true, pro_only: false, description: "Create a new empty glyph with optional Unicode codepoint and advance width." },
    ToolSpec { name: "set_glyph_contours", is_write: true, pro_only: false, description: "Draw or reshape one existing glyph: replaces all its contours (same shape as get_glyph; closed, no crossings, holes as separate contours) and optionally its width. Returns the stem thickness, and that of 'match' to compare with." },
];

pub fn find_tool(name: &str) -> Option<&'static ToolSpec> {
    A1_TOOLS.iter().find(|t| t.name == name)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FontMeta {
    pub family_name: String,
    pub style_name: String,
    pub upm: i32,
    pub ascender: f64,
    pub cap_height: f64,
    pub x_height: f64,
    pub descender: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlyphEntry {
    pub name: String,
    pub unicode: Option<u32>,
    pub category: String,
    pub filled: bool,
    pub width: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandEntry {
    pub id: String,
    pub title: String,
    pub shortcut: String,
    pub pro: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentErrorKind {
    Disabled,
    PermissionDenied,
    TokenLimitReached,
    UnknownTool,
    ProRequired,
    UiBlocked,
    InvalidInput,
    NotFound,
    Internal,
}

#[derive(Debug, Clone)]
pub struct AgentError {
    pub kind: AgentErrorKind,
    pub message: String,
}

impl AgentError {
    pub fn new(kind: AgentErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
}

impl std::fmt::Display for AgentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

#[derive(Debug, Clone)]
pub struct ToolOutcome {
    pub result: Value,
    pub summary: String,
    pub undo_label: Option<String>,
    pub changed: bool,
}

/// Host abstraction implemented by `EditorApp` (or an in-memory mock in tests).
pub trait FontHost {
    fn font_meta(&self) -> FontMeta;
    fn list_glyphs(&self) -> Vec<GlyphEntry>;
    fn resolve_char(&self, ch: char) -> Option<String>;
    fn get_glyph(&self, name: &str) -> Option<Glyph>;
    fn get_resolved_glyph(&self, name: &str) -> Option<Glyph>;
    fn set_glyph(&mut self, name: &str, glyph: Glyph) -> Result<(), String>;
    fn kerning_model(&self) -> KerningModel;
    fn set_kerning_model(&mut self, model: KerningModel) -> Result<(), String>;
    fn ai_commands(&self, pro: bool) -> Vec<CommandEntry>;
    fn run_ai_command(&mut self, id: &str) -> Result<String, String>;
    fn begin_ai_undo(&mut self) -> Value;
    fn commit_ai_undo(&mut self, snapshot: Value, label: &str);
    fn check_ignore_for(&self, _name: &str) -> Vec<String> {
        Vec::new()
    }
    fn create_glyph(&mut self, _name: &str, _unicode: Option<u32>, _width: f64) -> Result<(), String> {
        Err("create_glyph is not supported by this host.".to_string())
    }
}

#[derive(Debug, Clone)]
pub struct ExecutionPolicy {
    pub permission: PermissionLevel,
    pub pro: bool,
    pub ui_blocked: bool,
    pub tokens_used: u64,
    pub token_limit: u64,
}

pub fn execute_tool(
    host: &mut dyn FontHost,
    policy: &ExecutionPolicy,
    tool: &str,
    args: Value,
) -> Result<ToolOutcome, AgentError> {
    if policy.permission == PermissionLevel::Off {
        return Err(AgentError::new(
            AgentErrorKind::Disabled,
            "Buka aplikasi dan nyalakan Pengaturan › AI › Izinkan AI luar",
        ));
    }
    if policy.token_limit > 0 && policy.tokens_used >= policy.token_limit {
        return Err(AgentError::new(
            AgentErrorKind::TokenLimitReached,
            format!("Session token limit ({}) reached.", policy.token_limit),
        ));
    }
    let spec = find_tool(tool).ok_or_else(|| {
        AgentError::new(AgentErrorKind::UnknownTool, format!("Unknown or disallowed tool: {tool}"))
    })?;
    if spec.pro_only && !policy.pro {
        return Err(AgentError::new(AgentErrorKind::ProRequired, "Pro mode is required for this tool."));
    }
    if spec.is_write {
        if policy.permission == PermissionLevel::ReadOnly {
            return Err(AgentError::new(
                AgentErrorKind::PermissionDenied,
                format!("Permission level is ReadOnly; '{tool}' requires write permission."),
            ));
        }
        if policy.ui_blocked {
            return Err(AgentError::new(
                AgentErrorKind::UiBlocked,
                "Mutating tools are blocked while a tour or dialog is open.",
            ));
        }
    }

    match tool {
        "font_info" => run_font_info(host),
        "list_glyphs" => run_list_glyphs(host, &args),
        "get_glyph" => run_get_glyph(host, &args),
        "render_glyph" => run_render_glyph(host, &args),
        "render_text" => run_render_text(host, &args),
        "get_spacing" => run_get_spacing(host, &args),
        "get_kerning" => run_get_kerning(host, &args),
        "list_groups" => run_list_groups(host),
        "list_commands" => run_list_commands(host, policy.pro),
        "set_spacing" => run_set_spacing(host, &args),
        "set_kerning" => run_set_kerning(host, &args),
        "auto_space" => run_auto_space(host, &args),
        "kern_to_distance" => run_kern_to_distance(host, &args),
        "set_group" => run_set_group(host, &args),
        "run_command" => run_command(host, policy.pro, &args),
        "run_checks" => run_checks(host, &args),
        "fix_findings" => run_fix_findings(host, &args),
        "transform_glyphs" => run_transform_glyphs(host, policy.pro, &args),
        "create_glyph" => run_create_glyph(host, &args),
        "set_glyph_contours" => run_set_glyph_contours(host, &args),
        _ => Err(AgentError::new(AgentErrorKind::UnknownTool, format!("Unknown tool: {tool}"))),
    }
}

fn inv(msg: impl Into<String>) -> AgentError {
    AgentError::new(AgentErrorKind::InvalidInput, msg)
}

fn resolve_glyph_name(host: &dyn FontHost, args: &Value) -> Result<String, AgentError> {
    if let Some(name) = args.get("name").and_then(Value::as_str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(inv("Glyph name cannot be empty."));
        }
        return Ok(trimmed.to_string());
    }
    if let Some(ch_str) = args.get("char").and_then(Value::as_str) {
        let mut chars = ch_str.chars();
        let ch = chars.next().ok_or_else(|| inv("'char' must be a single character."))?;
        if chars.next().is_some() {
            return Err(inv("'char' must be a single character."));
        }
        return host.resolve_char(ch).ok_or_else(|| {
            AgentError::new(AgentErrorKind::NotFound, format!("No glyph mapped to '{ch}'."))
        });
    }
    Err(inv("Provide 'name' or 'char'."))
}

fn finite_f64(val: &Value, field: &str) -> Result<f64, AgentError> {
    let v = val.as_f64().ok_or_else(|| inv(format!("'{field}' must be a finite number.")))?;
    if !v.is_finite() {
        return Err(inv(format!("'{field}' must be finite.")));
    }
    Ok(v)
}

fn run_font_info(host: &dyn FontHost) -> Result<ToolOutcome, AgentError> {
    let meta = host.font_meta();
    let glyphs = host.list_glyphs();
    let total = glyphs.len();
    let filled = glyphs.iter().filter(|g| g.filled).count();
    let progress = if total == 0 { 0.0 } else { filled as f64 / total as f64 };
    Ok(ToolOutcome {
        result: json!({
            "family_name": meta.family_name,
            "style_name": meta.style_name,
            "upm": meta.upm,
            "metrics": {
                "ascender": meta.ascender,
                "cap_height": meta.cap_height,
                "x_height": meta.x_height,
                "descender": meta.descender
            },
            "glyph_count": total,
            "filled_count": filled,
            "progress": progress
        }),
        summary: "Read font info".to_string(),
        undo_label: None,
        changed: false,
    })
}

fn run_list_glyphs(host: &dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let category = args.get("category").and_then(Value::as_str).unwrap_or("all");
    if !["all", "upper", "lower", "digits", "punct", "other"].contains(&category) {
        return Err(inv(format!("Invalid category '{category}'.")));
    }
    let query = args.get("query").and_then(Value::as_str).unwrap_or("").to_lowercase();
    let filled_only = args.get("filled_only").and_then(Value::as_bool).unwrap_or(false);
    let mut items: Vec<GlyphEntry> = host
        .list_glyphs()
        .into_iter()
        .filter(|g| category == "all" || g.category == category)
        .filter(|g| !filled_only || g.filled)
        .filter(|g| {
            if query.is_empty() {
                return true;
            }
            g.name.to_lowercase().contains(&query)
                || g.unicode.and_then(char::from_u32).is_some_and(|c| c.to_string().to_lowercase().contains(&query))
        })
        .collect();
    let total_matched = items.len();
    items.truncate(MAX_GLYPHS_PER_CALL);
    Ok(ToolOutcome {
        result: json!({ "total": total_matched, "glyphs": items }),
        summary: format!("Listed {} glyphs", items.len()),
        undo_label: None,
        changed: false,
    })
}

fn run_get_glyph(host: &dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let name = resolve_glyph_name(host, args)?;
    let g = host.get_glyph(&name).ok_or_else(|| {
        AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{name}' not found."))
    })?;
    let (left, right) = g.bearings();
    let contours_json: Vec<Value> = g
        .contours
        .iter()
        .map(|c| {
            let nodes: Vec<Value> = c
                .nodes
                .iter()
                .map(|n| {
                    json!({
                        "x": n.p.x,
                        "y": n.p.y,
                        "smooth": n.smooth,
                        "incoming": n.incoming.map(|p| json!({"x": p.x, "y": p.y})),
                        "outgoing": n.outgoing.map(|p| json!({"x": p.x, "y": p.y})),
                    })
                })
                .collect();
            json!({ "closed": c.closed, "nodes": nodes })
        })
        .collect();
    let components_json: Vec<Value> = g
        .components
        .iter()
        .map(|c| json!({ "base": c.base, "transform": c.transform }))
        .collect();
    let anchors_json: Vec<Value> = g
        .anchors
        .iter()
        .map(|a| json!({ "name": a.name, "x": a.x, "y": a.y }))
        .collect();
    Ok(ToolOutcome {
        result: json!({
            "name": name,
            "width": g.width,
            "left": left,
            "right": right,
            "contours": contours_json,
            "components": components_json,
            "anchors": anchors_json,
        }),
        summary: format!("Read glyph '{name}'"),
        undo_label: None,
        changed: false,
    })
}

fn run_render_glyph(host: &dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let name = resolve_glyph_name(host, args)?;
    let g = host.get_resolved_glyph(&name).ok_or_else(|| {
        AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{name}' not found."))
    })?;
    let format = args.get("format").and_then(Value::as_str).unwrap_or("png");
    if format == "svg" {
        let path = render::glyph_svg_path(&g);
        return Ok(ToolOutcome {
            result: json!({ "name": name, "format": "svg", "path": path, "width": g.width }),
            summary: format!("Rendered SVG path for '{name}'"),
            undo_label: None,
            changed: false,
        });
    }
    if format != "png" {
        return Err(inv("format must be 'png' or 'svg'."));
    }
    let size = args.get("size").and_then(Value::as_u64).unwrap_or(256);
    if !(32..=1024).contains(&size) {
        return Err(inv("size must be between 32 and 1024."));
    }
    let meta = host.font_meta();
    let png_bytes = render::render_glyph_png(&g, meta.upm, meta.ascender, meta.descender, size as u32)
        .map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
    Ok(ToolOutcome {
        result: json!({
            "name": name,
            "format": "png",
            "width": size,
            "height": size,
            "png_base64": render::to_base64(&png_bytes),
        }),
        summary: format!("Rendered PNG for '{name}'"),
        undo_label: None,
        changed: false,
    })
}

fn run_render_text(host: &dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let text = args.get("text").and_then(Value::as_str).ok_or_else(|| inv("'text' is required."))?;
    if text.chars().count() > MAX_GLYPHS_PER_CALL {
        return Err(inv(format!("'text' exceeds {MAX_GLYPHS_PER_CALL} characters.")));
    }
    let size = args.get("size").and_then(Value::as_u64).unwrap_or(96);
    if !(24..=400).contains(&size) {
        return Err(inv("size must be between 24 and 400."));
    }
    let width = args.get("width").and_then(Value::as_u64).unwrap_or(800);
    if !(100..=2000).contains(&width) {
        return Err(inv("width must be between 100 and 2000."));
    }
    let height = args.get("height").and_then(Value::as_u64).unwrap_or(140);
    if !(40..=600).contains(&height) {
        return Err(inv("height must be between 40 and 600."));
    }
    let kerning_enabled = args.get("kerning").and_then(Value::as_bool).unwrap_or(true);
    let meta = host.font_meta();
    let km = host.kerning_model();
    let chars: Vec<char> = text.chars().collect();
    let mut items = Vec::with_capacity(chars.len());
    for (i, &ch) in chars.iter().enumerate() {
        let gname = host.resolve_char(ch);
        let resolved = gname.as_deref().and_then(|n| host.get_resolved_glyph(n));
        let mut adv = match (&resolved, ch) {
            (Some(g), c) if g.node_count() > 0 || c == ' ' => g.width,
            _ => meta.upm as f64 * 0.5,
        };
        if kerning_enabled {
            if let (Some(n1), Some(&next_ch)) = (gname.as_deref(), chars.get(i + 1)) {
                if let Some(n2) = host.resolve_char(next_ch) {
                    adv += km.resolve(n1, &n2).value as f64;
                }
            }
        }
        items.push((resolved, ch, adv));
    }
    let png_bytes = render::render_text_png(&items, meta.upm, width as u32, height as u32, size as f32)
        .map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
    Ok(ToolOutcome {
        result: json!({
            "format": "png",
            "width": width,
            "height": height,
            "png_base64": render::to_base64(&png_bytes),
        }),
        summary: format!("Rendered text ({} chars)", chars.len()),
        undo_label: None,
        changed: false,
    })
}

fn run_get_spacing(host: &dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let names = args
        .get("glyphs")
        .and_then(Value::as_array)
        .ok_or_else(|| inv("'glyphs' array is required."))?;
    if names.len() > MAX_GLYPHS_PER_CALL {
        return Err(inv(format!("At most {MAX_GLYPHS_PER_CALL} glyphs per call; split into smaller batches.")));
    }
    let mut out = Vec::with_capacity(names.len());
    for item in names {
        let name = item.as_str().ok_or_else(|| inv("Each glyph name must be a string."))?;
        let g = host.get_glyph(name).ok_or_else(|| {
            AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{name}' not found."))
        })?;
        let (left, right) = g.bearings();
        out.push(json!({ "name": name, "left": left, "width": g.width, "right": right }));
    }
    Ok(ToolOutcome {
        result: json!({ "glyphs": out }),
        summary: format!("Read spacing for {} glyphs", out.len()),
        undo_label: None,
        changed: false,
    })
}

fn run_get_kerning(host: &dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let km = host.kerning_model();
    let left_filter = args.get("left").and_then(Value::as_str);
    let right_filter = args.get("right").and_then(Value::as_str);
    let pairs: Vec<Value> = km
        .pairs
        .iter()
        .filter(|((l, r), _)| left_filter.is_none_or(|f| l == f) && right_filter.is_none_or(|f| r == f))
        .take(MAX_KERN_PAIRS_PER_CALL)
        .map(|((l, r), v)| json!({ "left": l, "right": r, "value": v }))
        .collect();
    Ok(ToolOutcome {
        result: json!({ "total_pairs": km.pairs.len(), "pairs": pairs }),
        summary: format!("Read {} kerning pairs", pairs.len()),
        undo_label: None,
        changed: false,
    })
}

fn run_list_groups(host: &dyn FontHost) -> Result<ToolOutcome, AgentError> {
    let km = host.kerning_model();
    Ok(ToolOutcome {
        result: json!({
            "groups": km.groups,
        }),
        summary: format!("Listed {} kerning groups", km.groups.len()),
        undo_label: None,
        changed: false,
    })
}

fn run_list_commands(host: &dyn FontHost, pro: bool) -> Result<ToolOutcome, AgentError> {
    let cmds = host.ai_commands(pro);
    Ok(ToolOutcome {
        result: json!({ "commands": cmds }),
        summary: format!("Listed {} AI-safe commands", cmds.len()),
        undo_label: None,
        changed: false,
    })
}

fn run_set_spacing(host: &mut dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let items = args
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| inv("'items' array is required."))?;
    if items.is_empty() {
        return Err(inv("'items' cannot be empty."));
    }
    if items.len() > MAX_GLYPHS_PER_CALL {
        return Err(inv(format!("At most {MAX_GLYPHS_PER_CALL} glyphs per call; split into smaller batches.")));
    }
    let meta = host.font_meta();
    let max_coord = (meta.upm as f64) * 4.0;
    let mut staged: Vec<(String, Glyph)> = Vec::with_capacity(items.len());
    for item in items {
        let name = item
            .get("glyph")
            .and_then(Value::as_str)
            .ok_or_else(|| inv("Each item requires 'glyph'."))?;
        let mut g = host.get_glyph(name).ok_or_else(|| {
            AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{name}' not found."))
        })?;
        if let Some(v) = item.get("left").filter(|v| !v.is_null()) {
            let l = finite_f64(v, "left")?;
            if l.abs() > max_coord {
                return Err(inv(format!("'left' out of range (±{max_coord}).")));
            }
            g.set_left(l);
        }
        if let Some(v) = item.get("right").filter(|v| !v.is_null()) {
            let r = finite_f64(v, "right")?;
            if r.abs() > max_coord {
                return Err(inv(format!("'right' out of range (±{max_coord}).")));
            }
            g.set_right(r);
        }
        if let Some(v) = item.get("width").filter(|v| !v.is_null()) {
            let w = finite_f64(v, "width")?;
            if w < 0.0 || w > max_coord {
                return Err(inv(format!("'width' out of range (0..={max_coord}).")));
            }
            g.width = w;
        }
        if item.get("center").and_then(Value::as_bool) == Some(true) {
            g.center();
        }
        staged.push((name.to_string(), g));
    }

    let snap = host.begin_ai_undo();
    for (name, g) in staged {
        host.set_glyph(&name, g).map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
    }
    let summary = format!("set spacing on {} glyph(s)", items.len());
    let undo_label = format!("AI: {summary}");
    host.commit_ai_undo(snap, &undo_label);
    Ok(ToolOutcome {
        result: json!({ "updated": items.len(), "summary": summary }),
        summary,
        undo_label: Some(undo_label),
        changed: true,
    })
}

fn run_set_kerning(host: &mut dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let pairs = args
        .get("pairs")
        .and_then(Value::as_array)
        .ok_or_else(|| inv("'pairs' array is required."))?;
    if pairs.is_empty() {
        return Err(inv("'pairs' cannot be empty."));
    }
    if pairs.len() > MAX_KERN_PAIRS_PER_CALL {
        return Err(inv(format!(
            "At most {MAX_KERN_PAIRS_PER_CALL} kerning pairs per call; split into smaller batches."
        )));
    }
    let meta = host.font_meta();
    let mut km = host.kerning_model();
    for item in pairs {
        let left = item.get("left").and_then(Value::as_str).ok_or_else(|| inv("Each pair requires 'left'."))?;
        let right = item.get("right").and_then(Value::as_str).ok_or_else(|| inv("Each pair requires 'right'."))?;
        let val = item
            .get("value")
            .and_then(Value::as_i64)
            .ok_or_else(|| inv("Each pair requires integer 'value'."))?;
        let val_i32 = i32::try_from(val).map_err(|_| inv("Kerning value out of i32 range."))?;
        km.set_effective(left, right, val_i32, meta.upm)
            .map_err(inv)?;
    }

    let snap = host.begin_ai_undo();
    host.set_kerning_model(km).map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
    let summary = format!("set kerning on {} pair(s)", pairs.len());
    let undo_label = format!("AI: {summary}");
    host.commit_ai_undo(snap, &undo_label);
    Ok(ToolOutcome {
        result: json!({ "updated": pairs.len(), "summary": summary }),
        summary,
        undo_label: Some(undo_label),
        changed: true,
    })
}

fn run_auto_space(host: &mut dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let names = args
        .get("glyphs")
        .and_then(Value::as_array)
        .ok_or_else(|| inv("'glyphs' array is required."))?;
    if names.is_empty() || names.len() > MAX_GLYPHS_PER_CALL {
        return Err(inv(format!("'glyphs' must have 1..={MAX_GLYPHS_PER_CALL} entries.")));
    }
    let tightness = args.get("tightness").filter(|v| !v.is_null()).map(|v| finite_f64(v, "tightness")).transpose()?.unwrap_or(0.0);
    if !(-200.0..=200.0).contains(&tightness) {
        return Err(inv("'tightness' must be between -200 and 200."));
    }
    let meta = host.font_meta();
    let ref_glyph = host
        .resolve_char('n')
        .or_else(|| host.resolve_char('H'))
        .and_then(|n| host.get_resolved_glyph(&n))
        .unwrap_or_default();
    let mut staged = Vec::new();
    let mut skipped = 0usize;
    for item in names {
        let name = item.as_str().ok_or_else(|| inv("Each glyph name must be a string."))?;
        let mut g = host.get_glyph(name).ok_or_else(|| {
            AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{name}' not found."))
        })?;
        if g.node_count() == 0 {
            skipped += 1;
            continue;
        }
        if let Some((l, r)) = auto_space_bearings(&g, &ref_glyph, 0.0, meta.x_height, 0.15, tightness, false) {
            g.set_left(l);
            g.set_right(r);
            staged.push((name.to_string(), g));
        } else {
            skipped += 1;
        }
    }
    let changed_count = staged.len();
    let snap = host.begin_ai_undo();
    for (name, g) in staged {
        host.set_glyph(&name, g).map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
    }
    let summary = format!("auto-space {changed_count} glyph(s)");
    let undo_label = format!("AI: {summary}");
    if changed_count > 0 {
        host.commit_ai_undo(snap, &undo_label);
    }
    Ok(ToolOutcome {
        result: json!({ "updated": changed_count, "skipped": skipped, "summary": summary }),
        summary,
        undo_label: if changed_count > 0 { Some(undo_label) } else { None },
        changed: changed_count > 0,
    })
}

fn run_kern_to_distance(host: &mut dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let pairs = args
        .get("pairs")
        .and_then(Value::as_array)
        .ok_or_else(|| inv("'pairs' array is required."))?;
    if pairs.is_empty() || pairs.len() > MAX_KERN_PAIRS_PER_CALL {
        return Err(inv(format!("'pairs' must have 1..={MAX_KERN_PAIRS_PER_CALL} entries.")));
    }
    let meta = host.font_meta();
    let target = args.get("target").filter(|v| !v.is_null()).map(|v| finite_f64(v, "target")).transpose()?.unwrap_or(80.0);
    if !(0.0..=meta.upm as f64).contains(&target) {
        return Err(inv(format!("'target' must be between 0 and {}.", meta.upm)));
    }
    let min_delta = args.get("min_delta").and_then(Value::as_i64).unwrap_or(5);
    if !(0..=200).contains(&min_delta) {
        return Err(inv("'min_delta' must be between 0 and 200."));
    }
    let mut km = host.kerning_model();
    let mut updated = 0usize;
    let mut skipped = 0usize;
    for item in pairs {
        let left = item.get("left").and_then(Value::as_str).ok_or_else(|| inv("Each pair requires 'left'."))?;
        let right = item.get("right").and_then(Value::as_str).ok_or_else(|| inv("Each pair requires 'right'."))?;
        let lg = host.get_resolved_glyph(left).ok_or_else(|| {
            AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{left}' not found."))
        })?;
        let rg = host.get_resolved_glyph(right).ok_or_else(|| {
            AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{right}' not found."))
        })?;
        let current = km.resolve(left, right).value;
        if let Some(new_val) = kern_to_gap(&lg, &rg, current, target, min_delta as i32, meta.upm) {
            km.set_effective(left, right, new_val, meta.upm).map_err(inv)?;
            updated += 1;
        } else {
            skipped += 1;
        }
    }
    let snap = host.begin_ai_undo();
    if updated > 0 {
        host.set_kerning_model(km).map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
    }
    let summary = format!("kern to distance on {updated} pair(s)");
    let undo_label = format!("AI: {summary}");
    if updated > 0 {
        host.commit_ai_undo(snap, &undo_label);
    }
    Ok(ToolOutcome {
        result: json!({ "updated": updated, "skipped": skipped, "summary": summary }),
        summary,
        undo_label: if updated > 0 { Some(undo_label) } else { None },
        changed: updated > 0,
    })
}

fn run_set_group(host: &mut dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let group = args.get("group").and_then(Value::as_str).ok_or_else(|| inv("'group' is required."))?;
    let glyph = args.get("glyph").and_then(Value::as_str).ok_or_else(|| inv("'glyph' is required."))?;
    let add = args.get("add").and_then(Value::as_bool).ok_or_else(|| inv("'add' bool is required."))?;
    if host.get_glyph(glyph).is_none() {
        return Err(AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{glyph}' not found.")));
    }
    let mut km = host.kerning_model();
    if add {
        km.add_to_group(group, glyph, true).map_err(inv)?;
    } else {
        km.remove_from_group(group, glyph);
    }
    let snap = host.begin_ai_undo();
    host.set_kerning_model(km).map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
    let summary = if add { format!("add '{glyph}' to {group}") } else { format!("remove '{glyph}' from {group}") };
    let undo_label = format!("AI: {summary}");
    host.commit_ai_undo(snap, &undo_label);
    Ok(ToolOutcome {
        result: json!({ "group": group, "glyph": glyph, "added": add }),
        summary,
        undo_label: Some(undo_label),
        changed: true,
    })
}

fn run_command(host: &mut dyn FontHost, pro: bool, args: &Value) -> Result<ToolOutcome, AgentError> {
    let id = args.get("id").and_then(Value::as_str).ok_or_else(|| inv("'id' is required."))?;
    let allowed = host.ai_commands(pro);
    if !allowed.iter().any(|c| c.id == id) {
        return Err(AgentError::new(
            AgentErrorKind::PermissionDenied,
            format!("Command '{id}' is not available or not marked AI-safe."),
        ));
    }
    let snap = host.begin_ai_undo();
    let msg = host.run_ai_command(id).map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
    let summary = format!("run command '{id}'");
    let undo_label = format!("AI: {summary}");
    host.commit_ai_undo(snap, &undo_label);
    Ok(ToolOutcome {
        result: json!({ "id": id, "message": msg }),
        summary,
        undo_label: Some(undo_label),
        changed: true,
    })
}

fn parse_rule_codes(args: &Value) -> Result<Option<BTreeSet<RuleCode>>, AgentError> {
    let Some(arr) = args.get("codes").and_then(Value::as_array) else {
        return Ok(None);
    };
    if arr.is_empty() {
        return Ok(None);
    }
    let mut set = BTreeSet::new();
    for v in arr {
        let s = v.as_str().ok_or_else(|| inv("Each code must be a string like 'C1'."))?;
        let code = RuleCode::from_code(s.trim()).ok_or_else(|| inv(format!("Unknown check code '{s}'.")))?;
        set.insert(code);
    }
    Ok(Some(set))
}

fn collect_host_findings(
    host: &dyn FontHost,
    glyph_filter: Option<&[String]>,
    code_filter: Option<&BTreeSet<RuleCode>>,
) -> Result<Vec<(String, font_editor_core::check::Finding)>, AgentError> {
    let entries = host.list_glyphs();
    let target_names: Vec<String> = if let Some(filter) = glyph_filter {
        let mut out = Vec::with_capacity(filter.len());
        for name in filter {
            if host.get_glyph(name).is_none() {
                return Err(AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{name}' not found.")));
            }
            out.push(name.clone());
        }
        out
    } else {
        entries.iter().map(|e| e.name.clone()).collect()
    };

    let mut all = Vec::new();
    for name in &target_names {
        let Some(g) = host.get_glyph(name) else { continue; };
        let ig = host.check_ignore_for(name);
        for f in check_glyph(name, &g, &ig) {
            if f.ignored {
                continue;
            }
            if let Some(cf) = code_filter {
                if !cf.contains(&f.code) {
                    continue;
                }
            }
            let id = format!(
                "{}:{}:{}:{}",
                f.glyph,
                f.code.as_str(),
                f.contour.map(|c| c.to_string()).unwrap_or_else(|| "-".into()),
                f.node.map(|n| n.to_string()).unwrap_or_else(|| "-".into())
            );
            all.push((id, f));
        }
    }

    if code_filter.is_none_or(|cf| cf.contains(&RuleCode::C9)) {
        let target_set: Option<BTreeSet<&str>> = glyph_filter.map(|f| f.iter().map(|s| s.as_str()).collect());
        let unicode_input: Vec<(String, Option<char>)> = entries
            .iter()
            .map(|e| (e.name.clone(), e.unicode.and_then(char::from_u32)))
            .collect();
        let ignores: BTreeMap<String, Vec<String>> = entries
            .iter()
            .map(|e| (e.name.clone(), host.check_ignore_for(&e.name)))
            .collect();
        for f in check_font_unicodes(&unicode_input, &ignores) {
            if f.ignored {
                continue;
            }
            if let Some(ts) = &target_set {
                if !ts.contains(f.glyph.as_str()) {
                    continue;
                }
            }
            let id = format!("{}:{}:-:-", f.glyph, f.code.as_str());
            all.push((id, f));
        }
    }

    // Disambiguate identical contour/node ids deterministically
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut unique = Vec::with_capacity(all.len());
    for (base_id, f) in all {
        let n = counts.entry(base_id.clone()).or_insert(0);
        let final_id = if *n == 0 { base_id } else { format!("{base_id}#{}", *n) };
        *n += 1;
        unique.push((final_id, f));
    }
    Ok(unique)
}

fn finding_messages(code: RuleCode, detail: &str) -> (String, String) {
    let (id_base, en_base) = (code.label(false), code.label(true));
    if detail.is_empty() {
        (id_base.to_string(), en_base.to_string())
    } else {
        (format!("{id_base}: {detail}"), format!("{en_base}: {detail}"))
    }
}

fn run_checks(host: &dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let glyph_filter = match args.get("glyphs").and_then(Value::as_array) {
        Some(arr) if !arr.is_empty() => {
            let mut list = Vec::with_capacity(arr.len());
            for v in arr {
                let s = v.as_str().ok_or_else(|| inv("Each glyph name must be a string."))?;
                list.push(s.to_string());
            }
            Some(list)
        }
        _ => None,
    };
    let code_filter = parse_rule_codes(args)?;
    let offset = match args.get("cursor") {
        None | Some(Value::Null) => 0usize,
        Some(Value::String(s)) => s.trim().parse::<usize>().map_err(|_| inv("Invalid cursor."))?,
        Some(Value::Number(n)) => n.as_u64().ok_or_else(|| inv("Invalid cursor."))? as usize,
        _ => return Err(inv("Invalid cursor.")),
    };

    let all = collect_host_findings(host, glyph_filter.as_deref(), code_filter.as_ref())?;
    let total = all.len();
    let end = (offset + MAX_CHECK_FINDINGS_PER_CALL).min(total);
    let page = if offset < total { &all[offset..end] } else { &[] };
    let next_cursor = (end < total).then(|| end.to_string());

    let findings_json: Vec<Value> = page
        .iter()
        .map(|(id, f)| {
            let (msg_id, msg_en) = finding_messages(f.code, &f.detail);
            json!({
                "id": id,
                "glyph": f.glyph,
                "code": f.code.as_str(),
                "severity": match f.severity { Severity::Error => "error", Severity::Warning => "warning" },
                "message_id": msg_id,
                "message_en": msg_en,
                "pos": f.pos.map(|p| json!({"x": p.x, "y": p.y})),
                "contour": f.contour,
                "node": f.node,
                "fixable": f.fixable,
            })
        })
        .collect();

    Ok(ToolOutcome {
        result: json!({
            "total": total,
            "count": findings_json.len(),
            "has_more": next_cursor.is_some(),
            "next_cursor": next_cursor,
            "findings": findings_json,
        }),
        summary: format!("Checked {} findings (returned {})", total, findings_json.len()),
        undo_label: None,
        changed: false,
    })
}

fn run_fix_findings(host: &mut dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let ids: Vec<String> = args
        .get("ids")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let glyphs_arg: Vec<String> = args
        .get("glyphs")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let code_filter = parse_rule_codes(args)?;

    if ids.is_empty() && glyphs_arg.is_empty() {
        return Err(inv("Provide 'ids' or 'glyphs' to fix_findings."));
    }

    let mut target_glyphs: BTreeSet<String> = BTreeSet::new();
    let mut id_targets: BTreeMap<String, Vec<(String, RuleCode, Option<usize>)>> = BTreeMap::new();
    let mut skipped: Vec<Value> = Vec::new();

    if !ids.is_empty() {
        let current = collect_host_findings(host, None, None)?;
        let by_id: BTreeMap<String, font_editor_core::check::Finding> = current.into_iter().collect();
        for id in &ids {
            if let Some(f) = by_id.get(id) {
                target_glyphs.insert(f.glyph.clone());
                if !f.code.auto_fixable() {
                    skipped.push(json!({
                        "id": id,
                        "glyph": f.glyph,
                        "code": f.code.as_str(),
                        "reason": "C9 requires manual review and cannot be auto-fixed."
                    }));
                } else {
                    id_targets
                        .entry(f.glyph.clone())
                        .or_default()
                        .push((id.clone(), f.code, f.contour));
                }
            } else {
                skipped.push(json!({
                    "id": id,
                    "reason": "Finding is no longer present."
                }));
            }
        }
    } else {
        for g in &glyphs_arg {
            if host.get_glyph(g).is_none() {
                return Err(AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{g}' not found.")));
            }
            target_glyphs.insert(g.clone());
        }
    }

    if target_glyphs.len() > MAX_GLYPHS_PER_CALL {
        return Err(inv(format!(
            "Cannot fix more than {MAX_GLYPHS_PER_CALL} glyphs in one call (got {}).",
            target_glyphs.len()
        )));
    }

    let snap = host.begin_ai_undo();
    let mut fixed: Vec<Value> = Vec::new();
    let mut changed_glyphs = 0usize;

    if !ids.is_empty() {
        for (gname, items) in id_targets {
            let Some(mut g) = host.get_glyph(&gname) else { continue; };
            let mut modified = false;
            for (id, code, contour) in items {
                if fix_finding(&mut g, code, contour) {
                    modified = true;
                    fixed.push(json!({ "id": id, "glyph": gname, "code": code.as_str() }));
                } else {
                    skipped.push(json!({
                        "id": id,
                        "glyph": gname,
                        "code": code.as_str(),
                        "reason": "Could not auto-fix finding."
                    }));
                }
            }
            if modified {
                host.set_glyph(&gname, g)
                    .map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
                changed_glyphs += 1;
            }
        }
    } else {
        for gname in &target_glyphs {
            let Some(mut g) = host.get_glyph(gname) else { continue; };
            let ig = host.check_ignore_for(gname);
            let before = g.clone();
            for _ in 0..8 {
                let findings = check_glyph(gname, &g, &ig);
                let mut any = false;
                for f in &findings {
                    if f.ignored {
                        continue;
                    }
                    if let Some(cf) = &code_filter {
                        if !cf.contains(&f.code) {
                            continue;
                        }
                    }
                    if !f.code.auto_fixable() {
                        continue;
                    }
                    if fix_finding(&mut g, f.code, f.contour) {
                        any = true;
                        fixed.push(json!({ "glyph": gname, "code": f.code.as_str() }));
                    }
                }
                if !any {
                    break;
                }
            }
            // Record C9 / non-fixable remaining findings in skipped
            for f in check_glyph(gname, &g, &ig) {
                if f.ignored || f.code.auto_fixable() {
                    continue;
                }
                if code_filter.as_ref().is_none_or(|cf| cf.contains(&f.code)) {
                    skipped.push(json!({
                        "glyph": gname,
                        "code": f.code.as_str(),
                        "reason": "C9 requires manual review and cannot be auto-fixed."
                    }));
                }
            }
            if g != before {
                host.set_glyph(gname, g)
                    .map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
                changed_glyphs += 1;
            }
        }
        // Also report C9 unicode duplicates on target glyphs in skipped
        if code_filter.as_ref().is_none_or(|cf| cf.contains(&RuleCode::C9)) {
            let entries = host.list_glyphs();
            let unicode_input: Vec<(String, Option<char>)> = entries
                .iter()
                .map(|e| (e.name.clone(), e.unicode.and_then(char::from_u32)))
                .collect();
            let ignores: BTreeMap<String, Vec<String>> = entries
                .iter()
                .map(|e| (e.name.clone(), host.check_ignore_for(&e.name)))
                .collect();
            for f in check_font_unicodes(&unicode_input, &ignores) {
                if !f.ignored && target_glyphs.contains(&f.glyph) {
                    skipped.push(json!({
                        "glyph": f.glyph,
                        "code": "C9",
                        "reason": "C9 requires manual review and cannot be auto-fixed."
                    }));
                }
            }
        }
    }

    let summary = format!("fix {} finding(s) across {} glyph(s)", fixed.len(), changed_glyphs);
    let undo_label = format!("AI: {summary}");
    if changed_glyphs > 0 {
        host.commit_ai_undo(snap, &undo_label);
    }
    Ok(ToolOutcome {
        result: json!({
            "fixed_count": fixed.len(),
            "changed_glyphs": changed_glyphs,
            "fixed": fixed,
            "skipped": skipped,
        }),
        summary,
        undo_label: (changed_glyphs > 0).then_some(undo_label),
        changed: changed_glyphs > 0,
    })
}

fn parse_style_effect(pro: bool, args: &Value) -> Result<(StyleEffect, &'static str), AgentError> {
    let effect_name = args
        .get("effect")
        .and_then(Value::as_str)
        .ok_or_else(|| inv("'effect' is required."))?;

    let is_pro_effect = matches!(effect_name, "outline" | "shadow" | "ink_trap" | "stroke_to_shape");
    if is_pro_effect && !pro {
        return Err(AgentError::new(
            AgentErrorKind::ProRequired,
            format!("Style effect '{effect_name}' requires Pro mode."),
        ));
    }

    match effect_name {
        "weight" => {
            let v = finite_f64(args.get("value").ok_or_else(|| inv("'value' is required."))?, "value")?;
            if !(-100.0..=100.0).contains(&v) {
                return Err(inv("weight value must be in -100..=100."));
            }
            Ok((StyleEffect::Bolden { delta: v }, "weight"))
        }
        "slant" => {
            let v = finite_f64(args.get("value").ok_or_else(|| inv("'value' is required."))?, "value")?;
            if !(-30.0..=30.0).contains(&v) {
                return Err(inv("slant value must be in -30..=30 degrees."));
            }
            Ok((StyleEffect::Slant { degrees: v }, "slant"))
        }
        "width" => {
            let v = finite_f64(args.get("value").ok_or_else(|| inv("'value' is required."))?, "value")?;
            if !(50.0..=200.0).contains(&v) {
                return Err(inv("width value must be in 50..=200 percent."));
            }
            Ok((StyleEffect::ScaleWidth { percent: v }, "width"))
        }
        "round_corners" => {
            let v = finite_f64(args.get("value").ok_or_else(|| inv("'value' is required."))?, "value")?;
            if !(0.0..=200.0).contains(&v) {
                return Err(inv("round_corners value must be in 0..=200."));
            }
            Ok((StyleEffect::RoundCorners { radius: v }, "round_corners"))
        }
        "outline" => {
            let v = finite_f64(args.get("value").ok_or_else(|| inv("'value' is required."))?, "value")?;
            if !(4.0..=100.0).contains(&v) {
                return Err(inv("outline value must be in 4..=100."));
            }
            Ok((StyleEffect::Outline { thickness: v }, "outline"))
        }
        "shadow" => {
            let (dx, dy) = if let (Some(dxv), Some(dyv)) = (args.get("dx"), args.get("dy")) {
                (finite_f64(dxv, "dx")?, finite_f64(dyv, "dy")?)
            } else {
                let v = finite_f64(args.get("value").ok_or_else(|| inv("'value' (or 'dx'/'dy') is required."))?, "value")?;
                (v, -v)
            };
            if !(-200.0..=200.0).contains(&dx) || !(-200.0..=200.0).contains(&dy) {
                return Err(inv("shadow offset must be in -200..=200."));
            }
            Ok((StyleEffect::Shadow { dx, dy }, "shadow"))
        }
        "ink_trap" => {
            let v = finite_f64(args.get("value").ok_or_else(|| inv("'value' is required."))?, "value")?;
            if !(2.0..=60.0).contains(&v) {
                return Err(inv("ink_trap value must be in 2..=60."));
            }
            Ok((StyleEffect::InkTrap { depth: v }, "ink_trap"))
        }
        "stroke_to_shape" => {
            let v = finite_f64(args.get("value").ok_or_else(|| inv("'value' is required."))?, "value")?;
            if !(4.0..=200.0).contains(&v) {
                return Err(inv("stroke_to_shape value must be in 4..=200."));
            }
            let round_cap = args.get("round_cap").and_then(Value::as_bool).unwrap_or(false);
            Ok((StyleEffect::StrokeToShape { width: v, round_cap }, "stroke_to_shape"))
        }
        _ => Err(inv(format!("Unknown style effect '{effect_name}'."))),
    }
}

fn run_transform_glyphs(host: &mut dyn FontHost, pro: bool, args: &Value) -> Result<ToolOutcome, AgentError> {
    let arr = args
        .get("glyphs")
        .and_then(Value::as_array)
        .ok_or_else(|| inv("'glyphs' array is required."))?;
    if arr.is_empty() || arr.len() > MAX_GLYPHS_PER_CALL {
        return Err(inv(format!(
            "'glyphs' must contain between 1 and {MAX_GLYPHS_PER_CALL} names (got {}).",
            arr.len()
        )));
    }
    let (effect, effect_label) = parse_style_effect(pro, args)?;

    let mut names = Vec::with_capacity(arr.len());
    for v in arr {
        let name = v.as_str().ok_or_else(|| inv("Each glyph name must be a string."))?;
        if host.get_glyph(name).is_none() {
            return Err(AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{name}' not found.")));
        }
        names.push(name.to_string());
    }

    let snap = host.begin_ai_undo();
    let mut results = Vec::with_capacity(names.len());
    for name in &names {
        let Some(mut g) = host.get_glyph(name) else { continue; };
        apply_style_effect(&mut g, effect);
        let contours = g.contours.len();
        let width = g.width;
        host.set_glyph(name, g)
            .map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
        results.push(json!({ "glyph": name, "contours": contours, "width": width }));
    }
    let summary = format!("transform {} glyph(s) ({})", names.len(), effect_label);
    let undo_label = format!("AI: {summary}");
    host.commit_ai_undo(snap, &undo_label);
    Ok(ToolOutcome {
        result: json!({ "effect": effect_label, "count": results.len(), "glyphs": results }),
        summary,
        undo_label: Some(undo_label),
        changed: true,
    })
}

fn parse_unicode_arg(args: &Value) -> Result<Option<u32>, AgentError> {
    match args.get("unicode") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            let cp = n.as_u64().ok_or_else(|| inv("Invalid Unicode codepoint."))? as u32;
            if char::from_u32(cp).is_none() {
                return Err(inv(format!("Invalid Unicode scalar value U+{cp:04X}.")));
            }
            Ok(Some(cp))
        }
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            let hex = trimmed
                .strip_prefix("U+")
                .or_else(|| trimmed.strip_prefix("u+"))
                .or_else(|| trimmed.strip_prefix("0x"))
                .unwrap_or(trimmed);
            let cp = u32::from_str_radix(hex, 16).map_err(|_| inv(format!("Invalid Unicode '{s}'.")))?;
            if char::from_u32(cp).is_none() {
                return Err(inv(format!("Invalid Unicode scalar value U+{cp:04X}.")));
            }
            Ok(Some(cp))
        }
        _ => Err(inv("'unicode' must be a hex string or integer.")),
    }
}

fn run_create_glyph(host: &mut dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| inv("'name' is required."))?;
    if name.is_empty()
        || name.len() > 63
        || name.chars().any(|c| c.is_whitespace() || c.is_control())
        || name.contains('/')
        || name.contains('\\')
    {
        return Err(inv(
            "Invalid glyph name: must be 1..=63 characters with no whitespace or path separators.",
        ));
    }
    let unicode = parse_unicode_arg(args)?;
    let width = match args.get("width") {
        None | Some(Value::Null) => 600.0,
        Some(v) => {
            let w = finite_f64(v, "width")?;
            if !(0.0..=4000.0).contains(&w) {
                return Err(inv("width must be in 0..=4000."));
            }
            w
        }
    };

    if host.get_glyph(name).is_some() {
        return Err(inv(format!("Glyph '{name}' already exists.")));
    }
    if let Some(cp) = unicode {
        if let Some(owner) = host
            .list_glyphs()
            .into_iter()
            .find(|g| g.unicode == Some(cp))
            .map(|g| g.name)
        {
            return Err(inv(format!(
                "Unicode U+{cp:04X} is already used by glyph '{owner}'."
            )));
        }
    }

    let snap = host.begin_ai_undo();
    host.create_glyph(name, unicode, width).map_err(inv)?;
    let summary = format!("create glyph '{name}'");
    let undo_label = format!("AI: {summary}");
    host.commit_ai_undo(snap, &undo_label);
    Ok(ToolOutcome {
        result: json!({ "name": name, "unicode": unicode, "width": width }),
        summary,
        undo_label: Some(undo_label),
        changed: true,
    })
}

fn parse_draft_point(v: &Value, field: &str) -> Result<Point, AgentError> {
    let coord = |k: &str| finite_f64(v.get(k).unwrap_or(&Value::Null), &format!("{field}.{k}"));
    Ok(Point::new(coord("x")?, coord("y")?))
}

/// Reads `contours` in the shape `get_glyph` returns, so a reply can be edited and sent back.
fn parse_draft_contours(args: &Value) -> Result<Vec<Contour>, AgentError> {
    let list = args
        .get("contours")
        .and_then(Value::as_array)
        .ok_or_else(|| inv("'contours' must be an array."))?;
    let mut points = 0;
    list.iter()
        .enumerate()
        .map(|(ci, c)| {
            let nodes = c
                .get("nodes")
                .and_then(Value::as_array)
                .ok_or_else(|| inv(format!("contours[{ci}].nodes must be an array.")))?;
            points += nodes.len();
            if points > MAX_DRAFT_POINTS {
                return Err(inv(format!("At most {MAX_DRAFT_POINTS} points are allowed.")));
            }
            let nodes = nodes
                .iter()
                .enumerate()
                .map(|(ni, n)| {
                    let at = format!("contours[{ci}].nodes[{ni}]");
                    let handle = |k: &str| match n.get(k) {
                        None | Some(Value::Null) => Ok(None),
                        Some(v) => parse_draft_point(v, &format!("{at}.{k}")).map(Some),
                    };
                    Ok(Node {
                        p: parse_draft_point(n, &at)?,
                        incoming: handle("incoming")?,
                        outgoing: handle("outgoing")?,
                        smooth: n.get("smooth").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect::<Result<Vec<_>, AgentError>>()?;
            let closed = c.get("closed").and_then(Value::as_bool).unwrap_or(true);
            Ok(Contour { nodes, closed })
        })
        .collect()
}

fn run_set_glyph_contours(host: &mut dyn FontHost, args: &Value) -> Result<ToolOutcome, AgentError> {
    let name = resolve_glyph_name(host, args)?;
    let not_found = |n: &str| AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{n}' not found."));
    let mut glyph = host.get_glyph(&name).ok_or_else(|| {
        AgentError::new(AgentErrorKind::NotFound, format!("Glyph '{name}' not found. Create it with create_glyph first."))
    })?;
    if !glyph.components.is_empty() {
        return Err(inv(format!(
            "Glyph '{name}' is built from components. Edit the base glyph instead."
        )));
    }
    let width = match args.get("width") {
        None | Some(Value::Null) => glyph.width,
        Some(v) => {
            let w = finite_f64(v, "width")?;
            if !(0.0..=4000.0).contains(&w) {
                return Err(inv("width must be in 0..=4000."));
            }
            w.round()
        }
    };
    let reference = match args.get("match").and_then(Value::as_str).map(str::trim) {
        None | Some("") => None,
        Some(r) => {
            let mut chars = r.chars();
            let by_char = match (chars.next(), chars.next()) {
                (Some(ch), None) => host.resolve_char(ch),
                _ => None,
            };
            let r = by_char.unwrap_or_else(|| r.to_string());
            let stem = typical_stem(&host.get_resolved_glyph(&r).ok_or_else(|| not_found(&r))?);
            Some(json!({ "glyph": r, "stem": stem }))
        }
    };
    let contours = prepare_draft(parse_draft_contours(args)?, f64::from(host.font_meta().upm))
        .map_err(|e| inv(format!("Drawing refused, {e}.")))?;

    let changed = glyph.contours != contours || glyph.width != width;
    glyph.contours = contours;
    glyph.width = width;
    let (left, right) = glyph.bearings();
    let result = json!({
        "name": name,
        "width": width,
        "left": left,
        "right": right,
        "contours": glyph.contours.len(),
        "points": glyph.node_count(),
        "stem": typical_stem(&glyph),
        "match": reference,
        "changed": changed,
    });
    let summary = format!("draw glyph '{name}'");
    let undo_label = changed.then(|| format!("AI: {summary}"));
    if let Some(label) = &undo_label {
        let snap = host.begin_ai_undo();
        host.set_glyph(&name, glyph)
            .map_err(|e| AgentError::new(AgentErrorKind::Internal, e))?;
        host.commit_ai_undo(snap, label);
    }
    Ok(ToolOutcome { result, summary, undo_label, changed })
}

#[allow(dead_code)]
fn _keep_btree(_: BTreeMap<String, String>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use font_editor_core::rectangle;

    struct MockHost {
        glyphs: BTreeMap<String, Glyph>,
        chars: BTreeMap<char, String>,
        km: KerningModel,
        undo_labels: Vec<String>,
    }

    impl MockHost {
        fn new() -> Self {
            let mut glyphs = BTreeMap::new();
            let mut chars = BTreeMap::new();
            let mut g_a = Glyph { contours: vec![rectangle((50.0, 0.0).into(), (450.0, 700.0).into())], width: 500.0, ..Default::default() };
            g_a.anchors.push(font_editor_core::Anchor { name: "top".into(), x: 250.0, y: 720.0 });
            glyphs.insert("A".into(), g_a);
            chars.insert('A', "A".into());
            let g_n = Glyph { contours: vec![rectangle((60.0, 0.0).into(), (440.0, 500.0).into())], width: 500.0, ..Default::default() };
            glyphs.insert("n".into(), g_n);
            chars.insert('n', "n".into());
            Self { glyphs, chars, km: KerningModel::default(), undo_labels: vec![] }
        }
    }

    impl FontHost for MockHost {
        fn font_meta(&self) -> FontMeta {
            FontMeta { family_name: "Test".into(), style_name: "Regular".into(), upm: 1000, ascender: 800.0, cap_height: 700.0, x_height: 500.0, descender: -200.0 }
        }
        fn list_glyphs(&self) -> Vec<GlyphEntry> {
            self.glyphs.iter().map(|(name, g)| GlyphEntry { name: name.clone(), unicode: None, category: "upper".into(), filled: g.node_count() > 0, width: g.width }).collect()
        }
        fn resolve_char(&self, ch: char) -> Option<String> { self.chars.get(&ch).cloned() }
        fn get_glyph(&self, name: &str) -> Option<Glyph> { self.glyphs.get(name).cloned() }
        fn get_resolved_glyph(&self, name: &str) -> Option<Glyph> { self.glyphs.get(name).cloned() }
        fn set_glyph(&mut self, name: &str, glyph: Glyph) -> Result<(), String> { self.glyphs.insert(name.into(), glyph); Ok(()) }
        fn kerning_model(&self) -> KerningModel { self.km.clone() }
        fn set_kerning_model(&mut self, model: KerningModel) -> Result<(), String> { self.km = model; Ok(()) }
        fn ai_commands(&self, _pro: bool) -> Vec<CommandEntry> {
            vec![CommandEntry { id: "center".into(), title: "Center".into(), shortcut: "".into(), pro: false }]
        }
        fn run_ai_command(&mut self, id: &str) -> Result<String, String> { Ok(format!("ran {id}")) }
        fn begin_ai_undo(&mut self) -> Value { json!({}) }
        fn commit_ai_undo(&mut self, _snapshot: Value, label: &str) { self.undo_labels.push(label.to_string()); }
    }

    fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Value {
        json!({ "closed": true, "nodes": [
            {"x": x0, "y": y0}, {"x": x1, "y": y0}, {"x": x1, "y": y1}, {"x": x0, "y": y1}
        ]})
    }

    #[test]
    fn set_glyph_contours_draws_in_one_undo_and_keeps_anchors() {
        let mut host = MockHost::new();
        let args = json!({
            "char": "A",
            "width": 620,
            "match": "n",
            "contours": [square(50.0, 0.0, 570.0, 700.0), square(150.0, 100.0, 470.0, 600.0)],
        });
        let out = execute_tool(&mut host, &pol(PermissionLevel::AutoPro), "set_glyph_contours", args.clone()).unwrap();
        assert!(out.changed);
        assert_eq!(host.undo_labels, ["AI: draw glyph 'A'"]);
        assert_eq!(out.result["stem"], 100.0);
        assert_eq!(out.result["match"], json!({"glyph": "n", "stem": 380.0}));
        let g = &host.glyphs["A"];
        assert_eq!((g.contours.len(), g.width, g.anchors.len()), (2, 620.0, 1));
        assert!(font_editor_core::boolean::check_winding_ok(&g.contours));

        // What get_glyph returns can be sent straight back, and the same drawing is no edit.
        let read = execute_tool(&mut host, &pol(PermissionLevel::AutoPro), "get_glyph", json!({"name": "A"})).unwrap();
        let same = json!({"name": "A", "contours": read.result["contours"]});
        let again = execute_tool(&mut host, &pol(PermissionLevel::AutoPro), "set_glyph_contours", same).unwrap();
        assert!(!again.changed && again.undo_label.is_none());
        assert_eq!(host.undo_labels.len(), 1);
    }

    #[test]
    fn set_glyph_contours_refuses_bad_input_without_touching_the_font() {
        let mut host = MockHost::new();
        let mut composite = Glyph::default();
        composite.components.push(font_editor_core::Component { base: "A".into(), transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] });
        host.glyphs.insert("Aacute".into(), composite);
        let before = host.glyphs.clone();
        let ok = square(0.0, 0.0, 300.0, 300.0);
        let crossing = json!({"nodes": [{"x": 0, "y": 0}, {"x": 400, "y": 400}, {"x": 400, "y": 0}, {"x": 0, "y": 400}]});
        let cases = [
            (json!({"name": "A"}), AgentErrorKind::InvalidInput),
            (json!({"name": "A", "contours": []}), AgentErrorKind::InvalidInput),
            (json!({"name": "A", "contours": [{"points": []}]}), AgentErrorKind::InvalidInput),
            (json!({"name": "A", "contours": [{"nodes": [{"x": "1", "y": 0}]}]}), AgentErrorKind::InvalidInput),
            (json!({"name": "A", "contours": [crossing]}), AgentErrorKind::InvalidInput),
            (json!({"name": "A", "contours": [square(0.0, 0.0, 9000.0, 10.0)]}), AgentErrorKind::InvalidInput),
            (json!({"name": "A", "contours": [ok], "width": -5}), AgentErrorKind::InvalidInput),
            (json!({"name": "A", "contours": [ok], "match": "missing"}), AgentErrorKind::NotFound),
            (json!({"name": "Aacute", "contours": [ok]}), AgentErrorKind::InvalidInput),
            (json!({"name": "S", "contours": [ok]}), AgentErrorKind::NotFound),
        ];
        for (args, kind) in cases {
            let err = execute_tool(&mut host, &pol(PermissionLevel::AutoPro), "set_glyph_contours", args.clone()).unwrap_err();
            assert_eq!(err.kind, kind, "{args}: {err}");
        }
        let err = execute_tool(&mut host, &pol(PermissionLevel::ReadOnly), "set_glyph_contours", json!({"name": "A", "contours": [ok]})).unwrap_err();
        assert_eq!(err.kind, AgentErrorKind::PermissionDenied);
        assert_eq!(host.glyphs, before);
        assert!(host.undo_labels.is_empty());
    }

    fn pol(permission: PermissionLevel) -> ExecutionPolicy {
        ExecutionPolicy { permission, pro: true, ui_blocked: false, tokens_used: 0, token_limit: 0 }
    }

    #[test]
    fn t102_readonly_rejects_set_kerning() {
        let mut h = MockHost::new();
        let err = execute_tool(&mut h, &pol(PermissionLevel::ReadOnly), "set_kerning", json!({ "pairs": [{"left":"A","right":"n","value":-40}] })).unwrap_err();
        assert_eq!(err.kind, AgentErrorKind::PermissionDenied);
        assert!(h.km.pairs.is_empty());
    }

    #[test]
    fn t104_rejects_over_limits_and_out_of_range_upm() {
        let mut h = MockHost::new();
        let over_glyphs: Vec<Value> = (0..201).map(|i| json!({"glyph": format!("g{i}"), "left": 50})).collect();
        let e1 = execute_tool(&mut h, &pol(PermissionLevel::AutoPro), "set_spacing", json!({"items": over_glyphs})).unwrap_err();
        assert_eq!(e1.kind, AgentErrorKind::InvalidInput);

        let over_pairs: Vec<Value> = (0..2001).map(|i| json!({"left":"A","right":format!("g{i}"),"value":-10})).collect();
        let e2 = execute_tool(&mut h, &pol(PermissionLevel::AutoPro), "set_kerning", json!({"pairs": over_pairs})).unwrap_err();
        assert_eq!(e2.kind, AgentErrorKind::InvalidInput);

        let e3 = execute_tool(&mut h, &pol(PermissionLevel::AutoPro), "set_kerning", json!({"pairs": [{"left":"A","right":"n","value":1001}]})).unwrap_err();
        assert_eq!(e3.kind, AgentErrorKind::InvalidInput);
        assert!(h.km.pairs.is_empty());
    }

    #[test]
    fn t105_destructive_and_outside_tools_do_not_exist() {
        let mut h = MockHost::new();
        for bad in ["delete_glyph", "delete_project", "open_project", "write_file", "export_font"] {
            let err = execute_tool(&mut h, &pol(PermissionLevel::AutoPro), bad, json!({})).unwrap_err();
            assert_eq!(err.kind, AgentErrorKind::UnknownTool);
        }
    }

    #[test]
    fn t110_token_limit_blocks_calls() {
        let mut h = MockHost::new();
        let p = ExecutionPolicy { permission: PermissionLevel::ReadOnly, pro: false, ui_blocked: false, tokens_used: 5000, token_limit: 5000 };
        let err = execute_tool(&mut h, &p, "font_info", json!({})).unwrap_err();
        assert_eq!(err.kind, AgentErrorKind::TokenLimitReached);
    }

    #[test]
    fn t106_and_a16_get_set_spacing_and_headless_png_render() {
        let mut h = MockHost::new();
        let g = execute_tool(&mut h, &pol(PermissionLevel::Ask), "get_glyph", json!({"name": "A"})).unwrap();
        assert_eq!(g.result["left"], 50.0);

        let res = execute_tool(&mut h, &pol(PermissionLevel::Ask), "set_spacing", json!({"items": [{"glyph": "A", "left": 80.0}]})).unwrap();
        assert!(res.changed);
        assert!(res.undo_label.as_deref().unwrap().starts_with("AI: "));
        // INV-3: anchor shifted by +30 along with contour
        assert_eq!(h.glyphs["A"].anchors[0].x, 280.0);

        let png_g = execute_tool(&mut h, &pol(PermissionLevel::ReadOnly), "render_glyph", json!({"name": "A", "size": 128})).unwrap();
        assert_eq!(png_g.result["format"], "png");
        let b64_g = png_g.result["png_base64"].as_str().unwrap();
        assert!(b64_g.starts_with("iVBORw0KGgo")); // PNG magic header in base64

        let png_t = execute_tool(&mut h, &pol(PermissionLevel::ReadOnly), "render_text", json!({"text": "An b", "size": 72})).unwrap();
        let b64_t = png_t.result["png_base64"].as_str().unwrap();
        assert!(b64_t.starts_with("iVBORw0KGgo"));
    }
}
