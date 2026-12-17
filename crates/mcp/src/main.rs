use rmcp::{
    ErrorData as McpError, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router,
    transport::stdio,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

const NOT_RUNNING_MSG: &str = "Buka aplikasi dan nyalakan Pengaturan › AI › Izinkan AI luar";

fn pipe_name() -> String {
    if let Ok(p) = std::env::var("AKSERA_MCP_PIPE") {
        if !p.trim().is_empty() {
            return p;
        }
    }
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "user".to_string());
    let clean: String = user
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    format!(r"\\.\pipe\aksera-mcp-{clean}")
}

fn token_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("AKSERA_MCP_TOKEN_FILE") {
        if !p.trim().is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("Aksera").join("mcp-token"))
}

#[derive(Deserialize)]
struct PipeResponse {
    ok: bool,
    result: Option<Value>,
    error: Option<String>,
}

fn forward_to_app(tool_name: &str, arguments: Value) -> Result<CallToolResult, McpError> {
    let Some(tp) = token_path() else {
        return Ok(CallToolResult::error(vec![ContentBlock::text(NOT_RUNNING_MSG)]));
    };
    let Ok(token) = std::fs::read_to_string(&tp) else {
        return Ok(CallToolResult::error(vec![ContentBlock::text(NOT_RUNNING_MSG)]));
    };
    let token = token.trim().to_string();
    if token.is_empty() {
        return Ok(CallToolResult::error(vec![ContentBlock::text(NOT_RUNNING_MSG)]));
    }

    let Ok(mut pipe) = std::fs::OpenOptions::new().read(true).write(true).open(pipe_name()) else {
        return Ok(CallToolResult::error(vec![ContentBlock::text(NOT_RUNNING_MSG)]));
    };

    let req = json!({
        "token": token,
        "tool": tool_name,
        "arguments": arguments,
    });
    let Ok(mut line) = serde_json::to_string(&req) else {
        return Ok(CallToolResult::error(vec![ContentBlock::text("Failed to encode request")]));
    };
    line.push('\n');
    if pipe.write_all(line.as_bytes()).is_err() || pipe.flush().is_err() {
        return Ok(CallToolResult::error(vec![ContentBlock::text(NOT_RUNNING_MSG)]));
    }

    let mut resp_line = String::new();
    let mut reader = BufReader::new(pipe);
    if reader.read_line(&mut resp_line).is_err() || resp_line.is_empty() {
        return Ok(CallToolResult::error(vec![ContentBlock::text(NOT_RUNNING_MSG)]));
    }

    match serde_json::from_str::<PipeResponse>(&resp_line) {
        Ok(r) if r.ok => {
            let text = r.result.map(|v| v.to_string()).unwrap_or_else(|| "{}".to_string());
            Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
        }
        Ok(r) => Ok(CallToolResult::error(vec![ContentBlock::text(
            r.error.unwrap_or_else(|| "Unknown error".to_string()),
        )])),
        Err(e) => Ok(CallToolResult::error(vec![ContentBlock::text(format!(
            "Invalid bridge response: {e}"
        ))])),
    }
}

#[derive(Deserialize, Serialize, schemars::JsonSchema, Default)]
struct ListGlyphsArgs {
    category: Option<String>,
    query: Option<String>,
    filled_only: Option<bool>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema, Default)]
struct GlyphTargetArgs {
    name: Option<String>,
    #[serde(rename = "char")]
    ch: Option<String>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema, Default)]
struct RenderGlyphArgs {
    name: Option<String>,
    #[serde(rename = "char")]
    ch: Option<String>,
    size: Option<u32>,
    format: Option<String>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct RenderTextArgs {
    text: String,
    size: Option<u32>,
    width: Option<u32>,
    height: Option<u32>,
    kerning: Option<bool>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct GetSpacingArgs {
    glyphs: Vec<String>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema, Default)]
struct GetKerningArgs {
    left: Option<String>,
    right: Option<String>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct SetSpacingItem {
    glyph: String,
    left: Option<f64>,
    width: Option<f64>,
    right: Option<f64>,
    center: Option<bool>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct SetSpacingArgs {
    items: Vec<SetSpacingItem>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct KernPairInput {
    left: String,
    right: String,
    value: i32,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct SetKerningArgs {
    pairs: Vec<KernPairInput>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct AutoSpaceArgs {
    glyphs: Vec<String>,
    tightness: Option<f64>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct PairRef {
    left: String,
    right: String,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct KernToDistanceArgs {
    pairs: Vec<PairRef>,
    target: Option<f64>,
    min_delta: Option<i32>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct SetGroupArgs {
    group: String,
    glyph: String,
    add: bool,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct RunCommandArgs {
    id: String,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema, Default)]
struct RunChecksArgs {
    glyphs: Option<Vec<String>>,
    codes: Option<Vec<String>>,
    cursor: Option<String>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema, Default)]
struct FixFindingsArgs {
    ids: Option<Vec<String>>,
    glyphs: Option<Vec<String>>,
    codes: Option<Vec<String>>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct TransformGlyphsArgs {
    glyphs: Vec<String>,
    effect: String,
    value: Option<f64>,
    dx: Option<f64>,
    dy: Option<f64>,
    round_cap: Option<bool>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
struct CreateGlyphArgs {
    name: String,
    unicode: Option<String>,
    width: Option<f64>,
}

#[derive(Clone)]
struct AkseraMcpServer {
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl AkseraMcpServer {
    fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }

    #[tool(description = "Read font metadata, UPM, metrics, glyph count, and completion progress.")]
    async fn font_info(&self) -> Result<CallToolResult, McpError> {
        forward_to_app("font_info", json!({}))
    }

    #[tool(description = "List glyphs with optional category, query, and filled_only filter.")]
    async fn list_glyphs(&self, Parameters(args): Parameters<ListGlyphsArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("list_glyphs", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Read glyph contours, components, anchors, width, and sidebearings.")]
    async fn get_glyph(&self, Parameters(args): Parameters<GlyphTargetArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("get_glyph", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Render one glyph to a PNG image (base64) or SVG path without a window.")]
    async fn render_glyph(&self, Parameters(args): Parameters<RenderGlyphArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("render_glyph", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Render preview text with current spacing and kerning to PNG (base64).")]
    async fn render_text(&self, Parameters(args): Parameters<RenderTextArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("render_text", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Read left, width, and right sidebearings for up to 200 glyphs.")]
    async fn get_spacing(&self, Parameters(args): Parameters<GetSpacingArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("get_spacing", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Read explicit kerning pairs.")]
    async fn get_kerning(&self, Parameters(args): Parameters<GetKerningArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("get_kerning", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "List kerning groups.")]
    async fn list_groups(&self) -> Result<CallToolResult, McpError> {
        forward_to_app("list_groups", json!({}))
    }

    #[tool(description = "List application commands marked safe for AI.")]
    async fn list_commands(&self) -> Result<CallToolResult, McpError> {
        forward_to_app("list_commands", json!({}))
    }

    #[tool(description = "Set left, width, right, or center on up to 200 glyphs.")]
    async fn set_spacing(&self, Parameters(args): Parameters<SetSpacingArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("set_spacing", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Set kerning values for up to 2000 pairs.")]
    async fn set_kerning(&self, Parameters(args): Parameters<SetKerningArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("set_kerning", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Run automatic spacing on up to 200 glyphs.")]
    async fn auto_space(&self, Parameters(args): Parameters<AutoSpaceArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("auto_space", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Compute kerning to target minimum gap for up to 2000 pairs.")]
    async fn kern_to_distance(&self, Parameters(args): Parameters<KernToDistanceArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("kern_to_distance", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Add or remove a glyph from a kerning group (Pro).")]
    async fn set_group(&self, Parameters(args): Parameters<SetGroupArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("set_group", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Run an application command marked safe for AI.")]
    async fn run_command(&self, Parameters(args): Parameters<RunCommandArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("run_command", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Run glyph quality checks (C1-C9) with optional glyph/code filters and cursor pagination (max 500).")]
    async fn run_checks(&self, Parameters(args): Parameters<RunChecksArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("run_checks", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Auto-fix check findings (C1-C8) by finding IDs or glyphs/codes (max 200 glyphs).")]
    async fn fix_findings(&self, Parameters(args): Parameters<FixFindingsArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("fix_findings", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Apply a style effect (weight, slant, width, round_corners; Pro: outline, shadow, ink_trap, stroke_to_shape) to up to 200 glyphs.")]
    async fn transform_glyphs(&self, Parameters(args): Parameters<TransformGlyphsArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("transform_glyphs", serde_json::to_value(args).unwrap_or_default())
    }

    #[tool(description = "Create a new empty glyph with optional Unicode codepoint and advance width.")]
    async fn create_glyph(&self, Parameters(args): Parameters<CreateGlyphArgs>) -> Result<CallToolResult, McpError> {
        forward_to_app("create_glyph", serde_json::to_value(args).unwrap_or_default())
    }
}

#[tool_handler]
impl ServerHandler for AkseraMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("aksera-mcp", env!("CARGO_PKG_VERSION")))
            .with_instructions("Aksera MCP server. Requires Aksera running with Settings > AI enabled.".to_string())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let service = AkseraMcpServer::new().serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
