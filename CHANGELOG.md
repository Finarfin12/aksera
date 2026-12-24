# 0.10.1, 2026-12-24

- **Filled / Outline preview synchronization (`crates/app/src/render.rs`, `panels.rs`, `style_ui.rs`, `spacing.rs`):** the bottom **Preview** strip, the **Glyphs** sidebar grid, **Font overview** cards (including live Agent previews), and the **Style** dock mini preview now follow the existing **Fill** toggle (`self.fill`) instead of always drawing outlines. Closed contours use even-odd scan conversion (`render::filled`) so inner counters stay transparent; open contours (`!c.closed`) stay visible as stroked curves even while **Fill** is active. `draw_preview_strip` caches each resolved glyph model once per distinct character.
- **Release license script (`packaging/third_party_licenses.ps1`):** added `BSL-1.0` to `$AllowedLicenses` so release packaging passes cleanly with current dependencies.
- **Tests:** added T1–T3 (`render::thumbnail` fill/outline and open contours) and T4–T5 (`draw_preview_strip` fill/outline).

# 0.10.0, 2026-12-24

- **Quality evaluation (`crates/agent/tests/real_ai_eval.rs`, ignored):** 12 fixed prompts (6 draw: `L, C, T, o, S, n`; 3 spacing; 3 kerning) run 3 times each with and without picture review via Claude Code CLI (72 runs total). Both modes passed 36/36; picture review stayed equal or tighter on median error (draw **0.0** vs 0.3, spacing **0.0** vs 0.0, kerning **0.0** vs 0.0; on `S` stem diff dropped from 16.2/5.6/0.9 to 0.2/0.1/0.0) with no visual regression, so **Check results with a picture** remains on by default.

- **Multiple choices (`crates/app/src/agent_choices.rs`, `agent_panel.rs`, `agent_extras.rs`, `crates/agent/src/chat_agent.rs`):** in **Agent** mode, choose **×1**, **×2**, or **×3** inside the compact composer card. Choices run sequentially from the same starting font snapshot so they stay independent, checking the shared cancel flag and session token limit before each choice. Completed choices appear as selectable cards with compact vector glyph thumbnails, font check score before/after, and changed glyph names; clicking a card updates the canvas preview. Multiple choices always wait for explicit confirmation, even in **Automatic** mode. **Apply** writes only the selected choice in one Undo step; if the font changed meanwhile, all waiting choices are refused and discarded. **Stop** discards the running choice while keeping completed choices offered, and tokens from all choices (including stopped late responses) count toward the session limit.
- **Live canvas preview and Agent cursor (`crates/app/src/agent_live.rs`, `main.rs`, `panels.rs`, `agent_panel.rs`):** `Progress::ToolDone` now carries the changed glyph shapes (up to 32 per step) for successful writes. While the Agent works, shapes appear on the canvas and in font overview cards in accent color with a **Preview** label and an animated **Agent** cursor (~1.2 s per glyph, arc-length based using Bezier subsegments). The document, dirty flag, Undo history and overview filled count do not change before **Apply**. The canvas follows the active glyph automatically and pauses when you switch glyphs, pan or zoom, showing a **Follow Agent** button. **Stop**, errors, **Discard**, **Apply**, switching projects or switching chats clear the preview. The final offered preview is replaced with `StagedChange::after` so it matches what will be applied.
- **Faster CLI calls and `Context` block (`crates/agent/src/cli_models.rs`, `providers.rs`, `chat_agent.rs`):** every request includes a compact `Context` block (capped at 12 KiB on whole-glyph boundaries) with font metrics, target glyph(s) and up to 4 shape-similar filled reference glyphs. Codex runs with `--ignore-user-config` and `-c model_reasoning_effort="medium"` (when supported and no custom `model_provider` or `profile` is set in top-level `config.toml`), preserving the user's top-level `model`. Only those three top-level key names are inspected. Claude Code passes `--effort medium` when supported. `TurnOutcome` records per-step AI and tool durations in memory.
- **Grouped read steps (`crates/app/src/agent_extras.rs`):** consecutive successful read calls of the same tool merge into a single collapsible row showing the count and clickable glyph names.
- **Compact Agent panel (`crates/app/src/agent_panel.rs`):** default width 260 (240 to 480) instead of 340, one rounded composer card with a round send, queue or stop button, flat header icons with a **⋯** menu (skills, apply mode, picture check, AI settings, close) and messages without boxes. The panel width was never saved between runs, so there is nothing to migrate.
- **Model picker (`crates/agent/src/cli_models.rs`, `providers.rs`, `crates/app/src/ai_models_ui.rs`):** replaces the engine list in the panel. Claude Code and Codex CLI report their models locally without a prompt; only model names are kept, never the account data in Claude Code's answer. New setting `selected_model` per CLI, passed as `--model`; `--model` or `-m` in your own arguments wins. Settings from 0.9.1 still load.
- **Rotating examples (`crates/app/src/agent_examples.rs`):** 16 prompts for each of the three states in EN and ID, 4 or 6 shown, new ones every 10 seconds with pauses and an **Other examples** button.
- **AI settings buttons no longer close the app (`crates/app/src/agent_panel.rs`):** **Choose AI** and **AI settings** in the Agent panel called a command that does not exist and ended the app; they now open Settings on its AI section.
- **Temporary folder clash fixed (`crates/io/src/export.rs`, `font_import.rs`):** two font compilations starting at the same moment could get the same temporary folder, then overwrite and delete each other's files. Every temporary name now carries a per-process counter, and the compile folder must be new.
- **Longer Agent turns (`crates/agent/src/chat_agent.rs`):** a safety limit of 60 steps in **Agent** and 8 in **Ask**, not shown on screen. The last two steps ask the model to tidy up and answer. Three identical calls in a row with the same result stop the turn.
- **Work at the step limit is kept (`chat_agent.rs`, `crates/app/src/agent_panel.rs`):** it is offered with **Apply** and **Discard**, also in **Automatic**. **Stop** and errors still leave no change.
- **Live step cards (`crates/app/src/agent_extras.rs`, `agent_panel.rs`):** the panel shows the current activity and elapsed time, one card per finished step (failed ones included) with glyph names that open the glyph, then duration, tokens and glyphs changed. There is no step counter.
- **Picture input for AI engines (`crates/agent/src/providers.rs`, `ai-provider-presets.json`):** used by the Agent's picture check. API providers accept several pictures. The Claude Code preset takes them as stream input and the Codex preset as temporary PNG files that are removed after the run. Saved settings that still match the shipped command learn this; edited commands and Gemini CLI stay text only.
- **Picture check of Agent work (`crates/agent/src/review.rs`, `chat_agent.rs`):** after a finished turn that changed a shape, width or kerning, a before and after sheet (up to 6 glyphs, 1,200 px wide, at most 1 MB) is sent to the same AI for one pass of up to 6 steps. **The pictures of the changed glyphs go to the chosen AI provider.** The pass keeps its changes only when the font check score does not drop; a lower score, an error or the step limit restores the result from before the check. **Stop** cancels the whole turn, and a turn stays one Undo step.
- **Panel (`crates/app/src/agent_panel.rs`, `preferences.rs`):** the switch **Check results with a picture** (on from the start, saved), a progress line while the picture is checked, a note when the AI cannot read pictures, and the outcome in the work summary.
- **Longer Anthropic answers for the Agent (`providers.rs`):** the Agent's API requests to Anthropic may answer with up to 4,096 tokens instead of 1,024. Other requests are unchanged.
- **Your own skills (`crates/agent/src/user_skills.rs`, `crates/app/src/agent_skills_ui.rs`):** create, edit and delete skills in the Agent panel, then run them with `/name`. Each skill is one Markdown file in the `agent-skills` folder of the app data. Names are 2 to 32 lower-case letters, digits or hyphens and cannot repeat a built-in name; the summary holds up to 120 characters, the instructions up to 8,000, and there can be 50 skills. A failed save keeps the dialog and its text.
- **The Agent opens a matching skill by itself (`chat_agent.rs`):** the prompt lists only names and summaries, and `load_skill` reads one skill per name per turn and lists it in the work summary. A skill cannot add tools, raise permissions or change the mode. The MCP server does not list `load_skill`.
- **Token counts from the AI engine (`crates/agent/src/providers.rs`):** Claude Code, Codex and API usage, cache included; an estimate is a fallback marked `±`. Side calls Claude Code makes with another model are not counted. The Codex preset now runs with `--json`.
- **No session token limit from the start (`providers.rs`):** a saved 50,000 changes to **No limit** once; other values stay, and 50,000 entered afterwards is kept.
- **Suggestions, Try again and a queue (`agent_extras.rs`):** suggestions in an empty chat, one retry button on a failed turn, up to 5 waiting requests; the queue pauses when a turn does not finish.
- **Reference pictures (`agent_extras.rs`, `import_ui.rs`):** up to 3 PNG or JPG pictures by button, drag or paste, re-encoded without metadata at up to 1,200 px. **They are sent to the chosen AI provider.** Adds the eframe `clipboard` feature.
- **Font brief (`crates/agent/src/font_brief.rs`, `crates/app/src/agent_brief_ui.rs`):** eight optional columns per project. **Fill from font** measures without AI, `propose_brief` only suggests, and nothing is kept before **Save brief**. **The saved brief, at most 4,000 characters, is sent to the chosen AI provider with every request of that project** as design direction, not permission.
- **Saved chats (`crates/app/src/agent_store.rs`):** chats and the brief are stored on the computer in `agent-chats` in the app data folder, one versioned JSON file per project location, never in font or project files and without API keys, pictures or glyph outlines. At most 50 chats and 5 MB per project. A broken file is renamed to `.rusak`, a file from a newer version is not overwritten. **Save as** takes the chats along, and one chat or all chats can be deleted.
- **Continue queue** now releases only the waiting requests of the open chat.
- **Tests:** TB-01 to TB-20, TB-26 to TB-52, plus the ignored real-AI tests `crates/agent/tests/real_ai_image.rs` and `real_ai_review.rs`, and `real_ai_skill.rs`.

# 0.9.1, 2026-12-22

- **Draw and redraw glyphs from a prompt (`crates/agent/src/lib.rs`, `chat_agent.rs`, `skills.rs`):** the new tool `set_glyph_contours` replaces the contours, and optionally the width, of one existing glyph as one undo step. Anchors stay, and a glyph built from components is refused. `match` reports the stem of a reference glyph next to the stem of the drawing. `/new-glyph` now reads related glyphs, creates the glyph when it is missing, and draws it.
- **Every drawing is checked first (`crates/core/src/glyph_draft.rs`):** open, crossing, repeated and empty contours, coordinates beyond twice the UPM, and more than 2,000 points are refused with the place to correct. Accepted contours get whole-unit coordinates, points at extremes, and correct directions for outlines and holes. A shape is never repaired by guessing.
- **Permissions:** the tool is a write tool, so Read only refuses it and the existing confirmation, undo and token limits apply.
- **MCP:** the MCP server does not list the new tool; its tool names and contracts are unchanged.
- **Tests:** 5 core tests, 2 agent tests and 1 app test for drawing, plus the ignored real-AI test `crates/agent/tests/real_ai_draw.rs`.

# 0.9.0, 2026-12-22

- **Agent panel (`crates/app/src/agent_panel.rs`, `crates/agent/src/chat_agent.rs`):** a side panel in the left rail (`Ctrl+J`, 280 to 480 px) with chat history, **Ask** and **Agent** modes, **Confirm** and **Automatic**, provider or model picker, and **Send/Stop**. Agent runs at most 8 steps on a private copy of the font and applies the result as one undo step; cancel, error, step limit, or a font edited in the meantime writes nothing. The font check score before and after comes from the same rules as the Check panel. `run_command` is not available to Agent.
- **Mentions and skills (`crates/agent/src/skills.rs`):** `@` completes glyphs, categories and kerning groups; `/` completes six skills in English and Indonesian.
- **Permissions:** AI permission levels, Pro rules and the session token limit are unchanged. Read only allows Ask only; Ask first always confirms. MCP tool names and contracts are unchanged.
- **Tests:** TA-01 to TA-11 unit and panel tests, plus the ignored real-AI test `crates/agent/tests/real_ai_agent.rs`.
- **Skill names follow the app language:** `/check-quality`, `/tidy-spacing`, `/kern-pairs`, `/change-style`, `/new-glyph` and `/release-pack` in English, with Indonesian names in the Indonesian interface. Either name works when typed.

# 0.8.0, 2026-12-21

- **Describe a style with a sentence, as a safe draft (`crates/core/src/style_intent.rs`, `crates/app/src/ai_p2.rs`):** **Style dock › Describe style with a sentence** turns a sentence such as "a bit bolder" into ONE supported effect and an amount. The AI only picks the effect and a number; the shape is always computed locally from the original glyphs with the same style engine, so the preview is exact. Unsupported wishes, unknown effects, and missing or non-numeric amounts are refused in words and change nothing. Amounts outside the allowed range are clamped and flagged. An intensity slider re-computes from the originals (never cumulative). Nothing is written before **Apply**; Apply rejects an out-of-date draft, a Pro effect without Pro, zero intensity, and any batch where one glyph fails (all-or-nothing), and is one undo step.
- **Release package (`crates/core/src/release_package.rs`):** **Export › Release package** builds a text package (name proposal, short and long description, specimen, license, notes) from real metadata. A missing license reads "not determined". AI claims such as "trademark-free", "all languages", "OFL", "public domain" or "official" are dropped, and the specimen is limited to characters the font really has. Save is UTF-8 without BOM and refuses to overwrite a file unless you tick the overwrite box. **Apply name** changes the family name only after a second, deliberate confirmation, and it is refused when the draft is out of date.
- **Both dialogs fit a 1366x768 screen and speak one language:** the release package is written fully in the app language (English or Indonesian), a font without a family name reads "This font" instead of a repeated placeholder, labels are shorter, singular and plural are right, and the dialogs open in the middle with their buttons inside the window.
- **AI settings (`crates/agent/src/providers.rs`, `assistance.rs`):** two new switches in **Settings › AI** (Style sentence, Release package); the feature count is now nine. The requests send only the sentence or the metadata (no outlines, no file paths). One request at a time; cancel drops a late answer.
- **Tests:** 11 core tests (style intent and release package), 4 prompt/parser tests, and 14 app tests (T-F4a/b/c, T-F5a/b/c, T-X2, T-X4, T-X5).

# 0.7.0, 2026-12-21

- **Style-consistency check as a safe draft (`crates/core/src/consistency.rs`, `crates/app/src/ai_drafts.rs`, `crates/app/src/ai_assist_ui.rs`):** **Spacing dock › Check consistency** measures glyphs locally (top and bottom edge, slant, and width inside hand-picked groups) and compares each with a reference letter or the family median. Rows are either a numeric violation (beyond tolerance) or a visual suspicion. Only a safe fix is offered: a shift when both edges moved equally, or a slant correction on a closed shape. Anything else is listed without a fix.
- **One-click kerning as a safe draft (`crates/core/src/kerning_draft.rs`):** **Spacing dock › Kern pairs** builds proposals for the selected pair, the pairs in the preview text, or all pairs with the same `kern_to_gap` engine as Kern to distance. Skipped rows say why (missing glyph, no shape, group name, no change, group conflict). Group changes show how many other pairs move too.
- **Draft cycle:** build locally, preview before/after, choose a subset, then press **Apply**. Nothing is written before Apply, also when AI permission is Auto in Pro. A draft made before another edit is rejected as out of date. Apply is all-or-nothing and is one undo step. Cancel, a failed or unusable AI answer, and closing the window leave the font as it was.
- **Optional AI explanation (`crates/agent/src/assistance.rs`):** the AI only explains and orders rows. Its numbers are ignored, unknown pairs are dropped, answers are capped at 64 KB and tolerate code fences. The request sends only the findings or pairs with old and new values (no outlines, no file paths). It can be cancelled, a late answer for a replaced draft is dropped, and the answer shows without moving the mouse. Two new switches in **Settings › AI** (Consistency, Kerning); the feature count is now seven.
- **Version baseline:** includes the 0.6.11 fixes (command search scroll, command-line app detection, MCP install, AI answer repaint) as a separate commit.
- **Apply message counts findings (`crates/app/src/ai_drafts.rs`):** applying a consistency draft with two findings on one glyph said "1 change applied". Findings that share a fix on the same glyph are now reported as "N findings fixed by changing G glyph(s)" (new text `ASSIST_APPLIED_FIXES`, both languages). The font change and the single undo step are unchanged. New test T-F2 (two findings on one glyph). Formatting and clippy cleanup of the files this feature added.
- **Measure and Ruler toolbar icons were swapped (`crates/app/src/commands.rs`):** Ruler (guidelines, `G`) now uses the ruler icon and Measure (distance and angle, `M`) uses the dividers icon. The Check consistency button keeps the ruler icon because it sits in the Spacing dock, not in the toolbar.
- **Preview strip explains each letter and opens it (`crates/app/src/spacing.rs`, `strings/en|id/ui.json`):** a drawn letter is shown as a thin outline and an undrawn letter as gray text, so a letter whose only contour is a plain rectangle looked like an empty box (reported for `T`). The font data was fine. Hovering a letter in the Preview now says whether it is drawn, not drawn yet, or not in the font yet, and a click opens it (a missing letter is added first, as one undo step). Letter interactions are registered while the pointer is over the strip, keeping a 200-letter preview fast during canvas edits (T-41).
- **Tests:** 13 core tests, 6 parser tests and 14 app tests (T-F2, T-F3a/b/c, T-X1..X5, stale and late-answer cases, strings in both languages, T-165 toolbar icons, T-166 preview hints, the `T` outline regression and click-to-open).

# 0.6.11, 2026-12-20

- **The command search scrolls (`crates/app/src/commands.rs`):** the `Ctrl+K` list ran past the bottom of the window and could not be scrolled. The list now fits the window at any size and scrolls to the last command, while the title and the search field stay in place. New text and reopening the window go back to the top.
- **Installed AI command-line apps are detected again (`crates/agent/src/providers.rs`):** the shipped preset file uses the format name `openai`, but the app only accepted `open_ai`, so the whole file was rejected without a message and both the command-line list and the provider presets were empty. Both names are accepted now, a missing or damaged preset file falls back to a built-in copy, and saved settings with an empty list are filled in. Commands you edited yourself are kept.
- **Detection runs in the background and tells you what to do:** Settings shows that it is checking, selects the first ready app when the chosen one is not available, and explains the next step when none is ready. Common install folders are searched as well as PATH.
- **Questions to Claude Code and Codex run reliably:** the question goes through standard input, so long and multi-line text arrives whole. Both run without tools or write access in an empty temporary folder, stop after three minutes, and show their own reason when they fail.
- **The answer appears by itself (`crates/app/src/ai_ui.rs`):** a finished AI answer stayed hidden until the mouse moved or a key was pressed. The window now checks for it while it waits.
- **Install the Aksera MCP server with one click (`crates/agent/src/mcp_install.rs`):** new buttons for Claude Desktop, Claude Code, and Codex. Other servers and settings in those apps stay as they are, the Claude Desktop settings file is backed up first, a damaged file is never overwritten, and clicking again is safe. The copy buttons are still there and now say "Copy".
- **Tests:** T-238, T-239 (command search), T-241 to T-246 and T-249 (preset file, saved settings, command-line apps, MCP installation, settings screen, waiting answer). Plans 5j and 5k, PRD AC-71-1..4 and AC-72-1..6.

# 0.6.10, 2026-12-20

- **The "Jelaskan" / Explain texts in the Check panel now describe the finding you clicked (`strings/en|id/ui.json`):** C3, C5, C6 and C7 explained a different problem and C8 was wrong, and C4 did not mention a contour that crosses itself. EXPLAIN_C3..C8 are rewritten to match what each check really tests (C3 missing extreme points, C4 overlapping or self-crossing contours, C5 identical duplicate contour, C6 tiny contour, C7 duplicate or redundant point, C8 empty, doubled or scaled component). C1, C2 and C9 were already right and are untouched.
- **One name per check (`RuleCode::label` in `crates/core/src/check.rs`):** the Check panel and the agent tool `run_checks` now take the rule name from the same place, so "C3" no longer has one name in the panel and another in the tool output. The check rules, severities, the Fix behavior, the JSON keys and the tool schema are unchanged.
- **Ask AI about a finding sends more (`explain_prompt` in `crates/app/src/ai_ui.rs`):** the prompt now carries the code, the rule name and the explanation text, not only the code. Unknown codes keep the short form.
- **Tests:** T-234 (each explanation names its own finding and none of the other eight; C3..C8 word for word), T-235 (panel and `run_checks` use the same names, JSON keys unchanged), T-236 (prompt carries code, name and explanation, tested offline). Plan 5i and PRD AC-70-1..4.

# 0.6.9, 2026-12-18

- **Error messages from the font libraries no longer say "UFO" (`crates/io/src/lib.rs`):** a failed Open, Save, Recover, Import or Export could still show the library's own wording ("cannot access UFO package", "failed to load UFO ..."). One function (`lib_error`) now rewrites every such message before it is shown, replacing the word with "project" ("proyek" in Indonesian). It is used by Open, Save, recovery of an interrupted save, the compile check, font import and TTF export. Your folder locations are never touched, so a `.ufo` suffix or a folder name containing the word stays as it is.
- **A missing project folder gets a clear message:** "The project folder was not found. It may have been moved or deleted." / "Folder proyek tidak ditemukan. Mungkin sudah dipindah atau dihapus." followed by the location (`FOLDER_NOT_FOUND`). The folder is checked before it is loaded.
- **A failed Open still changes nothing:** the open document, its location and its unsaved state stay exactly as they were.
- **Tests:** T-231 triggers real errors (missing folder, empty folder, broken `metainfo.plist`, broken `.glif`, a plain file named `.ufo`, a recovery journal beside a broken folder, saving into a broken folder, a failing export) in English and Indonesian; T-232 opens a broken and a missing project while another document with unsaved changes is open. Plan 5h and PRD AC-69-1..3.

# 0.6.8, 2026-12-18

- **The word "UFO" is gone from everything you read in the app:** menus, dialog titles, help, status messages and error messages now say "project" ("proyek" in Indonesian) in English and Indonesian (`strings/en|id/ui.json`, `strings/en|id/io.rs`, `crates/io/src/font_import.rs`, `crates/agent/src/lib.rs`). The project folder still ends in `.ufo` and the save format is unchanged, so old projects open and save exactly as before.
- **The file pickers have their own titles:** Open font says "Choose a font file" and Import SVG says "Choose an SVG file" (new keys `DIALOG_PICK_FONT`, `DIALOG_PICK_SVG`), no longer the project title. The Save as filter is named "Aksera project" / "Proyek Aksera" (`FILTER_PROJECT`).
- **Tests:** T-228 scans every English and Indonesian string for the word, T-229 checks that a legacy `.ufo` project opens, saves and Saves as with the same content and suffix. Plan 5g and PRD AC-68-1..3.

# 0.6.7, 2026-12-18

- **Open font and Import SVG show exactly one dialog (`crates/app/src/import_ui.rs`):** both commands opened the project folder picker first and the file picker second, and cancelling the first left an empty import window. They now call the file picker directly; cancelling changes nothing. The font picker offers only TTF, OTF, TTC and OTC (WOFF dropped onto the window still gets its explanation). A second Open font while an import is running is ignored.
- **Save can no longer go to the wrong folder (`crates/app/src/main.rs`):** the folder chosen for Open or Save as stayed in `next_path` after Cancel, so the next Save could write into a project that was never opened. Cancel (and a refused request during the tour) now clears it.
- **Finished font import respects unsaved changes:** the result goes through the normal Open check. With unsaved changes you are asked first; Cancel keeps your project and changes, the imported UFO stays on disk and the message names its folder (`FONT_IMPORT_KEPT`). The result waits while another confirmation is open or the tour runs, and the overview, the "not included" banner and the success message appear only after the project really opened; an open error is no longer overwritten by the success message.
- **Docs:** PRD AC-67-1..5, architecture section 15, plan 5f, tests T-219..T-227.

# 0.6.6, 2026-12-18

- **AI panel explains itself and has one switch per feature (`crates/agent/src/providers.rs`, `crates/app/src/ai_ui.rs`):** Settings › AI now says what the in-app engine is for, what each mode means, and lists five features (AI plan, Ask Tutor, Spacing feedback, Explain finding, Guess letters from photo), each with a description, where to open it, what it sends, and its own saved switch (`AiConfig.features`, all on for old `ai-providers.json`; the engine still starts Off).
- **A turned-off feature never sends a request (`ai_feature_blocker` / `ai_feature_gate`):** all five senders and their buttons use one check (feature off, engine off or external only, engine not ready, no image support, session token limit). The token limit now applies to every feature, a second request while one runs is refused, Spacing feedback and Guess letters from photo are refused in CLI mode (no image path), and Guess letters from photo now follows the selected engine mode.
- **Sample text:** the Spacing preview starts with `The quick brown fox jumps over the lazy dog.` (old `AVATAR Tokyo nonono` stays in the sample menu) and the Preview strip shrinks the text, never below 16 px, so the whole sentence is visible.
- **Docs:** PRD AC-66-1..6, architecture section 14, plan 5e, tests T-209..T-218.

# 0.6.5, 2026-12-17

- **Automatic Update Checker (`crates/app/src/updater.rs`, `crates/app/src/update_ui.rs`):** added **Settings > Updates** (and `Ctrl+K` **Check for updates** command) using `ureq 3.6.0`, `sha2 0.11.3`, and `semver 1.0.28` with zero telemetry, disabled startup auto-check by default (`Preferences.auto_check_update`), 3-second startup check with status bar notice when enabled, strict GitHub release URL/redirect/size (200 MB) and `SHA256SUMS.txt` verification via `%TEMP%` staging before moving to Downloads, save prompt + installer launch for installed builds (`unins000.exe`), and Explorer reveal + extract guidance for portable builds.

# 0.6.4, 2026-12-17

- **Windows Installer & Portable Release Packaging (`packaging/`):** added `packaging/build-release.ps1` to test, build `--release --locked --offline`, verify third-party licenses, package the 8-file `Aksera_0.6.4_x64-portable.zip`, compile the per-account Inno Setup installer `Aksera_0.6.4_x64-setup.exe` (`packaging/aksera.iss` with English and `packaging/Indonesian.isl`), and emit `SHA256SUMS.txt` into `target/dist/`.
- **Third-Party License Checker (`packaging/third_party_licenses.ps1`):** inspects `cargo metadata --offline --locked --filter-platform x86_64-pc-windows-gnu`, enforces the allowed SPDX license list (including `OR`/`AND` rules), fails on any unknown license, and generates `LICENSES-THIRD-PARTY.txt` with full license texts from local Cargo sources.
- **Ubuntu Font Licence 1.0 (`packaging/Ubuntu-font-1.0.txt`):** bundled the full Ubuntu Font Licence Version 1.0 text so release packages include complete license texts for `epaint_default_fonts` (`Ubuntu-font-1.0`).
- **Uninstall Cleanup & Instance Marker (`crates/app/src/main.rs`, `crates/app/src/export_ui.rs`, `crates/agent/src/keyring_store.rs`):** added `AkseraSingleInstance` Windows mutex marker at GUI startup for `CloseApplications=yes`, `--version` / `-V` output, and windowless `--uninstall-cleanup` (with optional `--purge-user-data` to remove `%APPDATA%\Aksera` and `Aksera/ai/*` entries in Windows Credential Manager without touching user font projects).
# 0.6.3, 2026-12-17

- **SVG Import (`crates/io/src/svg_import.rs`, `crates/app/src/import_ui.rs`):** **Project › Import SVG into active glyph...** (`Ctrl+K`, drag-and-drop `.svg`) powered by `usvg 0.45.1` (`default-features = false`, Apache-2.0 OR MIT). Flattens transforms/groups/`<use>`, converts `rect`/`circle`/`ellipse`/`polygon`/closed `polyline`/arcs/quadratic curves to cubic contours, normalizes `fill-rule="evenodd"` to nonzero with C2 winding, lists ignored items per kind with counts (text, raster images, gradients, fill colors, strokes, `clipPath`/`mask`/`filter`, open paths), enforces 5 MB / 20,000-point limits without loading external resources, and supports Letter kind scaling, preview, Replace/Append, and single undo.
- **Open TTF/OTF as New UFO Project (`crates/io/src/font_import.rs`, `crates/app/src/import_ui.rs`):** **Project › Open font...** (`Ctrl+K`, drag-and-drop when no project is open) powered by `skrifa 0.49.0` / `read-fonts 0.46.0`. Supports `.ttf`, `.otf`, `.ttc`/`.otc` collection picker, and variable fonts (default instance); rejects WOFF/WOFF2 with a clear message; previews family/style/glyph count/UPM/outline format, `OS/2.fsType` embedding permission (with yellow warning for Restricted), and excluded tables (kerning, OpenType features, hinting, bitmap, color, variation); prevents overwriting existing folders; converts TrueType quadratics to exact cubics and reverses TrueType winding, maps TrueType composites to UFO components, preserves `cmap` multi-Unicode mappings and `post`/CFF/fallback names, runs on a background thread with Cancel, and writes atomically via a temporary folder without touching the source file.

# 0.6.2, 2026-12-17

- **Photo to Letter (`A2b`, `crates/io/src/photo.rs`, `crates/app/src/photo_ui.rs`):** Glyph › Import letter photo cleans PNG/JPG photos offline (EXIF orientation, max 3,000 px downscale, Bradley-Roth + Otsu adaptive thresholding, ruled-line & speck removal, automatic ruled-line deskew up to ±15° without shape-guessing, manual Rotate slider ±15° at 0.5° steps with baseline guide, marching squares + `kurbo` trace, metric fitting, auto clean up, Replace/Append/Cancel, max 1,024 px background image, single undo).
- **Handwriting Sheets (`crates/io/src/handwriting.rs`):** Project › Create handwriting sheet generates vector PDFs (`A4`/`Letter`, 6×7 grid, 4 corner markers, guide lines, 12-dot page strip, matching JSON layout) without external PDF crates; Project › Import handwriting sheet aligns perspective via the 4 corner markers, reads the 12-dot code, crops boxes, and shows a status grid (`Ready` / `Empty` / `Failed`) with single-undo insertion.
- **Free-Photo Letter Guessing (`crates/io/src/free_photo.rs`):** Glyph › Import letters from free photo splits letters offline (merging `i`/`j` dots and diacritics), draws numbered boxes (`<= 1,568 px`), discloses provider before sending to vision-capable AI models, validates `{number: char}` JSON, and lets users edit/accept/reject in one undo (with manual fallback when AI is off).
- **Lessons (`Help › Lessons`):** added "Font from your handwriting" / "Font from your handwriting" (`LESSON_HANDWRITING_T`).

# 0.6.1, 2026-12-17

- **Check, Style, & Glyph Creation Tools for AI (`A2a`):** added `run_checks` (with C1–C9 / glyph filters and 500-finding cursor pagination), `fix_findings` (using the same `check.rs` auto-fix logic as the Check dock, skipping C9 with reasons, single `"AI: ..."` undo), `transform_glyphs` (using the exact `style.rs` effects and ranges, gating Pro effects in Easy mode), and `create_glyph` (UFO name validation and duplicate Unicode rejection naming the owning glyph, with no delete tool) across `crates/agent`, `crates/mcp`, and `crates/app`.
- **Explain Finding (`Check` dock):** added an Explain (`?`) button on every C1–C9 finding group with offline built-in ID/EN explanations (problem, impact, and how to fix) plus an optional "Ask AI about this glyph" action when an in-app AI provider is active (sending finding code/count, glyph summary, and `render_glyph` PNG when vision is supported, with per-session disclosure and token logging).
- **Nested Plan Undo Fix:** nested `begin_ai_undo` / `commit_ai_undo` calls from multi-step `Ctrl+K` plans now collapse into a single undo step that restores the entire project byte-for-byte.

# 0.6.0, 2026-12-17

- **Font Export (`TTF` + `WOFF2`, `Ctrl+Shift+E`):** Project › Export font opens the export dialog (`crates/io/src/export.rs`, `crates/app/src/export_ui.rs`) with TTF and WOFF2 toggles (OTF coming soon), destination folder picker (`<project>/export/`), overwrite confirmation, background compilation via `fontc 2.0.1` + `ttf2woff2 0.14.1` (MIT OR Apache-2.0; transitive `brotli 9.1.6` BSD-3-Clause AND MIT), atomic write via temp file, status bar progress with Cancel, and Open folder action on completion.
- **Pre-export Check:** validates `.notdef`, `space`, non-empty family/style, ascender/descender bounds, and C1–C9 errors (blocking export with Show/Fix actions and one-undo `.notdef`/`space` auto-creation), plus warnings for empty glyphs, unmapped glyphs, and dangling kerning.
- **Test in Windows & Test in Browser:** Project › Test in Windows installs a temporary per-account font (`%LOCALAPPDATA%\Microsoft\Windows\Fonts\Aksera-Uji-*.ttf`, `HKCU\...\Fonts`, `WM_FONTCHANGE`, `" Uji"`/`" Test"` family suffix) tracked in `%APPDATA%\Aksera\test-fonts.json` and automatically uninstalled on exit, next test, or next launch after a crash. Project › Test in browser generates an offline local `index.html` + WOFF2 with ID/EN pangrams, `A–Z`, `a–z`, `0–9`, stepped sizes, and free typing box.

# 0.5.0, 2026-12-16

- **External AI via MCP (`aksera-mcp.exe`):** stdio MCP server powered by `rmcp 3.15.0` (Apache-2.0) bridged over a user-scoped Windows named pipe (`\\.\pipe\aksera-mcp-<account>`) with a per-session random token (`%APPDATA%\Aksera\mcp-token`). Off until enabled in Settings › AI. Exposes 15 A1 tools (`font_info`, `list_glyphs`, `get_glyph`, `render_glyph`, `render_text`, `get_spacing`, `get_kerning`, `list_groups`, `list_commands`, `set_spacing`, `set_kerning`, `auto_space`, `kern_to_distance`, `set_group`, `run_command`) with hard bounds (`<= 200` glyphs / `<= 2,000` pairs), `ai`-marked commands, and single-step `"AI: ..."` undo.
- **Settings › AI (`crates/app/src/ai_ui.rs`, `crates/agent/src/providers.rs`, `crates/agent/src/keyring_store.rs`):** permission levels (Off / Read only / Read and edit, ask first / Read and edit without asking [Pro]), copy-ready Claude Desktop & Codex snippets, in-app AI engine (Off / Own API key / Subscription CLI / External AI only), dynamic provider list in `%APPDATA%\Aksera\ai-providers.json` (no keys) + quick presets in `ai-provider-presets.json`, API keys stored in Windows Credential Manager (`Aksera/ai/<provider>` via `keyring 4.2.0`), live model list fetching from Anthropic/OpenAI/Gemini endpoints (`ureq 3.6.0` + `rustls 0.23.49` + `ring 0.17.14`) with 24-hour cache in `%APPDATA%\Aksera\ai-models.json`, subscription CLI detection (`claude`, `codex`, `gemini` or custom CLI), and per-session token limits.
- **Permission Card, AI Activity Panel, Natural-Language `Ctrl+K`, & Tutor:** before/after preview permission card (`[Allow]` / `[Deny]`), AI Activity log (Window › AI Activity), plain-language planning in `Ctrl+K` (`[Run]` / `[Cancel]` with single undo), Help › Ask tutor (offline lesson search when AI is off), and Spacing › Ask feedback (sends `render_text` PNG when vision is supported).

# 0.4.2, 2026-12-16

- Knife tool (`K`) icon updated to `ico::KNIFE` (`egui-phosphor`) across toolbar, menu, and command palette.
- Text preview strip (`crates/app/src/spacing.rs`, used in bottom Draw strip and Spacing dock): empty or missing glyphs now render as faint gray UI-font letters (`weak_text_color`, 0.5 em advance) instead of placeholder boxes; spaces stay blank, and characters unsupported by the UI font render as a faint `·`.
- Added a subtle top-left `Pratinjau` / `Preview` label with localized tooltip on the preview strip.

# 0.4.1, 2026-12-16

- Style dock (`crates/core/src/style.rs`, `crates/app/src/style_ui.rs`) in Draw workspace: scope selector (This glyph / Selected glyphs / All glyphs), slider + numeric box per effect, faint canvas preview + mini dock preview before Apply, single undo per Apply, and automatic clean up after every effect so no new C1–C9 errors appear.
- Easy Style effects: Bolden / Thin (−100..+100 u, fixed sidebearings), Slant (−30°..+30° around baseline with extrema re-added), Scale width (50%..200% around glyph center), and Round corners (0..200 u for corners < 160°).
- Pro Style effects: Outline, Shadow, Ink trap, and Stroke to shape (flat or round cap).
- Freehand drawing tools (`crates/core/src/freehand.rs`): Pencil (`N`, `kurbo` curve fitting, Smoothness slider, auto-close within 8 px), Stem brush (`B`, fixed width with "From Measure" button, Round/Flat cap, auto-union), Knife (Pro, `K`, straight-line split via `boolean.rs`), and Ruler (Pro, `G`, UFO 3 glyph guidelines, `Shift` 15° lock, `Alt+drag` font guidelines).
- Sketch import and Auto trace (`crates/io/src/sketch.rs`): Glyph › Import sketch image (PNG/JPG decoded via `image 0.25.10` with offline `zune-jpeg 0.5.15` / `zune-core 0.5.3` MIT/Apache-2.0/Zlib, copied into UFO `images/` as PNG without modifying source), Clarity slider, unlockable background layer move, and Marching Squares + `kurbo` Auto trace with single undo.
- Help › Lessons adds two Style & Sketch lesson cards in ID and EN.
- Developer: `--zztest-dock style` added alongside `check|cleanup|thickness` (active only together with `--zztest-data`).

# 0.4.0, 2026-12-16

- Boolean geometry engine selected after T-150 head-to-head benchmark behind `crates/core/src/boolean.rs`: `linesweeper 0.5.0` (MIT OR Apache-2.0; transitive `rustc-hash 2.1.5` Apache-2.0 OR MIT) passed 81/81 operations with 0 failures, max 7.064 ms on a 1,000-node contour, and 26,036,501 bytes release binary (vs. `flo_curves 0.3.1`: 6 winding failures, `roots 0.0.6` BSD-2-Clause, 11.876 ms max, 26,435,305 bytes). `flo_curves` removed from dependencies.
- Outline checks C1–C9 (`crates/core/src/check.rs`): open contours, winding direction, missing extrema, overlaps/self-intersections, duplicate contours, tiny contours, redundant/duplicate points, problematic components, and duplicate Unicode codes across the font.
- Check & Clean up dock (`F7`): scope selector (This glyph / Selected glyphs / All glyphs), grouped error/warning findings, one-click Fix and Fix all (single undo with summary), jump to location, Ignore per glyph saved in UFO glyph lib `com.aksera.check.ignore`, live background check (500 ms debounce), incremental scan with progress bar and cancel for fonts > 2,000 glyphs, 6 px red error dot on glyph map cards, canvas check markers toggle, and clickable `⛔ N  ⚠ M` status bar indicator.
- Clean up panel: Auto clean up (overlap → winding → extrema → redundant points → round coordinates, single undo with component-skip note), Union, Subtract, Simplify with tolerance slider (0.5–10 units) and preview, Round coordinates, Add extrema, Fix direction; Pro adds Intersect, Balance handles, Harmonize, and numeric segment Tension (0–100%).
- Stem thickness map (Pro): horizontal slice comparison against `n`/`H` stem references (±10% neutral, orange thicker, blue thinner) with live value tooltip.
- Shape eraser tool (Pro, `Shift+E`): freehand drag with configurable brush width (4–200 units) subtracted from contours on release; single undo step, no undo on empty drag.
- Spacing workspace polish: friendly group labels in the Pairs dock ("Left group A, right V" / "Kelompok kiri A, kanan V") with raw `public.kern1/2` names in tooltip.
- Help › Lessons adds Check and Clean up cards in ID and EN.
- Developer: added `--zztest-dock check|cleanup|thickness` flag (active only together with `--zztest-data`).

# 0.3.0, 2026-12-16

- Spacing workspace (`Ctrl+2`): options bar (text presets, size 24–400, bearing numbers, kerning toggle), left tool strip (Select, Kerning, Hand, Zoom), horizontally scrollable edit row with edge dragging, kerning drag, and `Alt+←/→` (±10) / `Alt+Shift+←/→` (±1) nudges.
- Multi-line paragraph preview with Same/Custom tabs and dashed 0.5 em boxes for missing or empty glyphs, plus a 120 px bottom preview strip in the Draw workspace (toggled in Window menu, cached flattened outlines).
- Sidebearing model with anchors: setting left bearing shifts contours, components, and anchors together with whole-unit rounding and preserves INV-3; space glyphs expose width only.
- UFO 3 kerning and group model (`public.kern1.*` / `public.kern2.*`): strict lookup precedence, affected-pair count, exception creation, Pro exception audit and redundant cleanup, one group per side, ±UPM bounds, and preservation of non-kerning groups in `groups.plist`.
- Font-level chronological undo/redo timeline in the Spacing workspace across sidebearing, kerning, and group edits.
- Auto-space (depth-slice formula referencing `n`/`H`, Easy tightness `-50..+50`, Pro `D` and references) and Kern to distance (5-unit slice gap target, Pro minimum delta), each as a single undo step.
- Guided tour adds the "Type a word in preview" step and Help › Lessons adds four Spacing lesson cards in ID and EN.
- Developer: added `--zztest-workspace spacing` and `--zztest-spacing-text` QA flags (active only together with `--zztest-data`) for automated Spacing workspace capture without synthetic input.

# 0.2.6, 2026-12-16

- Glyph dock category filters converted to a single-row icon strip (`A`, `a`, `12`, `?!`, and glyph box with `⋯` for Extras — no `+`), minimum 30x28 logical targets, fitting inside the narrowest dock width.
- Localized tooltips show each category name and filled count (for example `Kapital (A–Z) · 3/26 terisi` / `Uppercase (A–Z) · 3/26 filled`); accessibility names match the category names. Other segment tabs remain text.

# 0.2.5, 2026-12-16

- Dock action buttons converted to consistent painter-drawn icon rows (minimum 28x28 logical targets) with localized tooltips, shortcuts, accessibility names, and specific disabled reasons.
- Outline dock: Delete point (dot with minus, `Delete` shortcut), Clear glyph (glyph box with slash, red only on hover), Close contour (shared with options bar), and Reverse contour (circle with two opposing arrows) grouped in one compact row.
- Other docks audited and updated: Reference glyph (Copy reference outlines), Components (Add component, painted Remove component cross), Spacing (Center), Transform (Mirror H, Mirror V, Apply), Point (Smooth, Corner, Straighten), Selected glyph (Open), and Snap (Reset measurement). Tabs, dropdowns, main menus, dialog buttons, and status text remain text.

# 0.2.4, 2026-12-16

- Final Aksera branding: embedded Windows .exe icon (`aksera.ico`), window/taskbar icon, menu bar mini logo, and theme-aware long logos on About and Welcome. Removed the temporary "Ak" monogram.
- Measure tool (`M`): drag to read distance, angle, and stem thickness at every contour intersection; Shift locks 0/45/90 degrees; clears on tool switch and is never saved to UFO.
- Live mirror toggle: mirrors drawn shapes (Pen, Rectangle, Ellipse) and dragged points across the glyph center width; joins half-contours on close without duplicating axis points; single undo step; turns off automatically on glyph switch.
- Overshoot zones toggle: displays horizontal overshoot bands at baseline, x-height, and cap height based on Canvas settings and marks curved extrema outside the bands.
- Compare glyph source in Reference glyph dock: pick another glyph from the project to show faintly alongside the system guide without saving it into the active glyph.
- Lessons dialog adds a "Drawing aids" card; updated ID/EN strings, F1 quick help, and README EN/ID with the long PNG logo.

# 0.2.3, 2026-12-16

- Aksera title, temporary Ak monogram, executable name and application-data migration.
- Icon workspace, save, search, help and settings controls; distinct contextual geometry icons.
- Separate zoom tools, anchored fixed steps, area zoom, Alt reversal and exact modifier shortcuts.
- Immediate five-section Settings, startup choices, corrupt-file backups, installed guide fonts, autosave retention and Pro shortcut editing.
- Shared painted close crosses across dialogs and document tabs, with localized names and 28-point targets.
- Existing Easy/Pro layout and project isolation retained; no new dependencies or later-stage tools.

# Changelog

## 0.2.2, Stage 2.13

- Fixed: Easy and Pro now reserve identical dock tab header space, so switching modes does not move other groups.

- Font overview no longer shows the glyph grid twice; the dock shows the selected glyph with an Open button.
- The status bar shows one message. Action results expire after 5 seconds or at the next action; errors stay until the next action.
- Guided practice: Next advances exactly one step. Already satisfied steps say so instead of skipping ahead.
- Transform rounds points, handles and component offsets to whole units in one undo step.
- Tabs for glyphs that no longer exist are closed on open, with a status message.
- Fixed: a relative `--zztest-data` path or an empty `APPDATA` no longer writes into the working folder.
- The tour's spacing step now scrolls the Spacing group into view in the dock.
- Shortened the English title of the last tour step to "Choose a mode" so it is not cut off.

## 0.2.1, Stage 2.11

Visual and layout overhaul. Font-specific workspace: menu bar with Window menu, contextual options bar, vertical tool bar, document tabs (fixed Font overview plus up to 12 glyph tabs), rulers in font units, resizable right dock with three collapsible tabbed groups, status bar with glyph navigation, and a Font info workspace. Layout and open tabs persist in the application settings, never in the UFO; Reset layout restores defaults. The tour highlights sections by identifier and its texts follow the new positions in English and Indonesian. No new dependencies. No Stage 3 features.

## 0.2.0, Stage 2

Project lifecycle and crash recovery; Western Latin glyph management; live components and accents; project undo; Easy/Pro modes; guided isolated practice; command palette and contextual help; editable font information; live English/Indonesian localization; native Windows project dialogs; library-only fontc compiler probe. No Stage 3 features or online release.

## 0.1.0

Stage 1b cubic outline editor and runtime tracing guides.
