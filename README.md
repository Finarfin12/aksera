![Aksera](assets/branding/aksera-long-4-terang-transparan-960.png)

# Aksera 0.9.1

Offline Windows font project editor, built with Rust and egui.

Website: https://finarfin12.github.io/aksera/ Switch between English and Indonesian in View > Language without restarting. On first launch the interface follows the Windows display language, using English for languages other than Indonesian.

## Download

Get the Windows 10/11 (x64) release from [GitHub Releases](https://github.com/Finarfin12/aksera/releases/latest):

- **Installer (`Aksera_0.6.4_x64-setup.exe`):** installs per account to `%LOCALAPPDATA%\Programs\Aksera` without administrator rights, adds a Start Menu shortcut (optional desktop shortcut), and offers English or Indonesian.
- **Portable ZIP (`Aksera_0.6.4_x64-portable.zip`):** extract anywhere and run `aksera.exe` (`aksera-mcp.exe` is only needed to connect Claude Desktop or Codex). No installation or administrator rights are required.

### Verify SHA-256

Every release includes `SHA256SUMS.txt`. Check the downloaded file in PowerShell before running it:

```powershell
Get-FileHash .\Aksera_0.6.4_x64-setup.exe -Algorithm SHA256
```

Compare the printed hash with the matching line in `SHA256SUMS.txt`.

### Windows SmartScreen

The executables are not code-signed yet, so Windows SmartScreen may show a warning on first launch. Choose **More info** and then **Run anyway** after verifying the SHA-256 checksum.

### Uninstall

Open **Windows Settings > Apps > Installed apps**, select **Aksera**, and choose **Uninstall**. The uninstaller removes any leftover temporary test fonts (`aksera.exe --uninstall-cleanup`) and asks whether to also delete Aksera settings, history, and saved API keys (`%APPDATA%\Aksera` and Windows Credential Manager entries). User font project folders are never touched.

## Updates

- Open **Settings > Updates** (or press `Ctrl+K` and run **Check for updates**) to check for a newer stable release on GitHub.
- **Privacy:** automatic startup checking is off by default (`Check automatically on startup`). When you check manually or enable startup checking, Aksera sends a single unauthenticated request to the public GitHub Releases API (`Finarfin12/aksera`) with no cookies, user IDs, or telemetry.
- **Verification and install:** downloads are restricted to official `Finarfin12/aksera` release URLs (HTTPS only, max 5 redirects, max 200 MB) and verified against `SHA256SUMS.txt` in a temporary folder before moving to your Downloads folder. Installed builds prompt to save unsaved work, launch the installer, and close Aksera. Portable builds highlight the downloaded ZIP in Explorer so you can extract it to a new folder while keeping your settings and API keys.

## Workflow

- Create a project or open a UFO folder through the native Windows dialog. Edit glyphs, then save through Project. Saves stage and read back the project before replacing the destination; an external edit is rejected. Crash journals restore the preceding complete project. A separate recovery copy updates after 60 seconds of unsaved work.
- Browse, search, add and delete Western European Latin glyphs. Draw cubic outlines with pen, rectangle and ellipse tools; move anchors and handles, split curves, snap, transform and adjust spacing. Each glyph has its own undo history; project operations also support undo.
- Use live components, choose a base and accent to build an accented glyph, or batch rename in Pro mode. Referenced glyph deletion and component cycles are rejected.
- Easy mode hides advanced controls. Pro exposes snapping controls, component offsets, batch rename and advanced font information. Switching modes retains the project and history.
- Open the guided practice from Help. The separate practice project never replaces the working font. Five available steps cover navigation, an o with opposite contours, a closed v, centering and mode choice. Escape pauses; lessons offer resume and restart. A step advances by itself only after new work; a step that is already satisfied says so and waits for Next.
- Ctrl+K searches commands in either language. F1 explains the hovered tool. Edit names, family, style, version, copyright and metrics in Font info. Pro adds OS/2 weight, hhea metrics and the final gasp range.
- The workspace follows a font-specific layout: a menu bar (Project, Edit, Glyph, View, Window, Help), a contextual options bar that follows the active tool, a vertical tool bar, document tabs, rulers in font units, a resizable right dock and a status bar. The status bar shows one message: an action result for 5 seconds, an error until the next action, otherwise the tool hint. While Font overview is active, the dock shows the selected glyph. The Draw and Font info workspaces switch from the menu bar without losing tabs, selection or undo history. A fixed Font overview tab is joined by one tab per open glyph, up to 12; the oldest inactive tab closes first.
- **Spacing workspace (`Ctrl+2`) and text preview:** switch between Draw (`Ctrl+1`), Spacing (`Ctrl+2`), and Font info (`Ctrl+3`) without losing state. Drag sidebearing edges or kerning pairs, nudge with `Alt+←/→` (±10) and `Alt+Shift+←/→` (±1), and compare with or without kerning. Missing or empty glyphs show as faint gray fallback letters (0.5 em advance; `·` when unsupported by UI font) under a small Preview label. A 120 px live preview strip sits above the status bar in Draw mode (toggle in Window).
- **Kerning groups and Auto tools:** UFO 3 `kerning.plist` and `groups.plist` (`public.kern1/2`) preserve non-kerning groups and support one group per side, ±UPM validation, exception audit (Pro), Auto-space, and Kern to distance, all with chronological font-level undo.
- **Check & Clean up (`F7`), Thickness map (Pro), and Shape eraser (Pro):** run live checks C1–C9 with one-click fixes, Fix all (single undo), per-glyph ignore stored in UFO `com.aksera.check.ignore`, incremental scan for fonts over 2,000 glyphs, red error dots on glyph cards, clickable `⛔/⚠` status bar counter, boolean operations powered by `linesweeper 0.5.0` (MIT OR Apache-2.0), Auto clean up, Simplify preview, Balance handles, Harmonize, Tension, stem thickness map (`n`/`H` reference), and freehand Shape eraser (`Shift+E`).
- **Style dock, freehand tools, and sketch tracing:** apply Bolden/Thin (fixed sidebearings), Slant, Scale width, Round corners, Outline, Shadow, Ink trap, and Stroke to shape with live canvas/dock preview and single undo; draw with Pencil (`N`), Stem brush (`B`, with "From Measure"), Knife (`K`), and Ruler (`G` for UFO 3 guidelines); import PNG/JPG sketches into UFO `images/` and run Auto trace (`marching squares` + `kurbo`).
- Guided tour includes the "Type a word in preview" step, and Help › Lessons includes Spacing, Check/Clean up, and Style/Sketch lesson cards.
- Open Settings with Ctrl+, to configure General, Appearance, Saving, Canvas, Shortcuts (Pro), and AI. Changes save immediately to `settings.json`; corrupt files are backed up automatically. Existing `FontEditor` application data migrates safely to `Aksera` on first launch.
- **Agent panel (`0.9.0`, `Ctrl+J`):** a side panel opened from the left rail that works with the AI engine chosen in **Settings › AI**. Type `@` to name a glyph, category or kerning group, and `/` for one of six skills (`/check-quality`, `/tidy-spacing`, `/kern-pairs`, `/change-style`, `/new-glyph`, `/release-pack`). Since `0.9.1` it also draws: ask for a new glyph or a redraw in your own words, or start with `/new-glyph`, and it reads related glyphs to follow their stroke weight. Broken outlines (open, crossing, repeated or empty) are refused, and glyphs built from components are left alone. Treat a drawn glyph as a first draft and refine it on the canvas. **Ask** only reads the font. **Agent** works on a private copy: nothing reaches the font while it runs, **Stop** or an error leaves it untouched, and the whole turn is one Undo step. With **Confirm** you press **Apply** first; **Automatic** needs Pro. From `0.10.0`, not yet released, a turn takes up to 24 steps in **Agent** and 8 in **Ask**, the panel shows the step it is on, and a turn that repeats the same call three times with the same result stops. Work that is cut off this way or at the step limit is kept for you to check, and always waits for **Apply** or **Discard**, also in **Automatic**. A result is refused when the font changed in the meantime. Also from `0.10.0`, when a finished **Agent** turn has changed a shape, a width or kerning, Aksera draws a before and after sheet and asks the same AI to look at it once and fix what is clearly wrong. **The pictures of the changed glyphs are sent to the AI provider you chose**, along with the text of the request. The check keeps its changes only when the font check score does not drop; otherwise, or when it fails or runs out of steps, the result is exactly what it was before the check. **Check the result with a picture** in the panel's settings menu is on from the start and can be turned off. It needs an AI that reads pictures (an API model with picture input, or the shipped Claude Code and Codex CLI commands); with any other engine the reply says the picture was not checked, and it is also skipped once the session token limit is reached. Each reply shows a work summary, the font check score before and after (computed locally), items that need attention, duration and tokens, with **Show** and **Undo changes**. Chats stay in memory and are never written into the font files.
- **AI & MCP (off until enabled):** Aksera works completely offline by default with no open pipes, ports, or outbound requests. Enable AI in **Settings › AI** to:
  - **Connect Claude Desktop, Claude Code, or Codex via MCP:** choose an external permission level (Read only, Ask first, or Auto in Pro) then click the install button for Claude Desktop, Claude Code, or Codex, or copy the ready-to-use configuration snippet pointing to `aksera-mcp.exe`. Aksera communicates over a local Windows named pipe (`\\.\pipe\aksera-mcp-<account>`) protected by a per-session random token.
  - **Use an in-app AI engine:** configure your own API key (Anthropic, OpenAI / compatible, or Gemini formats; keys are stored in Windows Credential Manager and never written to settings, project files, or logs; model lists are fetched live from the provider's endpoint) or detect an installed subscription CLI (`claude`, `codex`, `gemini`, or custom).
  - **What is sent:** only the active font summary, glyph outlines/metrics, check findings, or preview PNGs (`render_glyph`/`render_text`) needed for your request in `Ctrl+K`, **Help › Ask**, **Check › Explain**, or **Spacing › Ask feedback**. Write actions show a before/after permission card (`[Allow]` / `[Deny]`), record an entry in **Window › AI Activity**, and group changes into a single `"AI: ..."` undo step. Includes `run_checks` (cursor-paginated), `fix_findings`, `transform_glyphs`, and `create_glyph` (no glyph delete tool).
- **SVG & Font Import (`0.6.3`):**
  - **SVG into active glyph:** **Project › Import SVG into active glyph...** (`Ctrl+K`, or drag-and-drop `.svg`) flattens transforms and groups offline via `usvg 0.45.1`, converts `evenodd` rings and arcs/quadratics to C2-valid cubic contours, reports ignored elements (text, images, gradients, fill colors, strokes, `clipPath`/`mask`/`filter`, open paths) by count, enforces 5 MB / 20,000-point limits with no external loads, and supports Letter kind sizing, Replace/Append, and single undo.
  - **Open TTF/OTF/TTC/OTC:** **Project › Open font...** (`Ctrl+K`, or drag-and-drop when no project is open) reads fonts via `skrifa`/`read-fonts`, supports collection picking and default variable instances, previews summary, `fsType` embedding permissions, and excluded tables, converts quadratic curves and TrueType composites to UFO components on a background thread with Cancel, and writes atomically without modifying the original font file.
- **Photo & Handwriting Import (`0.6.2`):**
  - **Single-letter photo:** **Glyph › Import letter photo...** cleans PNG/JPG photos offline, removes ruled lines (auto-deskewing up to ±15° from ruled lines, or manual ±15° Rotate slider on plain paper), traces closed contours, fits to font metrics, and supports Replace/Append in one undo.
  - **Handwriting sheets:** **Project › Create handwriting sheet...** generates printable `A4`/`Letter` vector PDFs with 4 corner markers, guide lines, and a 12-dot page code; **Project › Import handwriting sheet...** straightens perspective, reads the page code, and imports ready boxes in one undo.
  - **Free-photo letter guess:** **Glyph › Import letters from free photo...** separates letters offline, optionally asks a vision-capable AI model to label each numbered box (with pre-send provider notice), and lets you edit/accept/reject before inserting in one undo.
- **Export (`Ctrl+Shift+E`) and Live Testing:**
  - **Export TTF & WOFF2:** open **Project › Export font** (`Ctrl+Shift+E`), choose TTF and/or WOFF2 (OTF coming soon), pick a destination folder, and export in the background with status-bar progress, Cancel, overwrite confirmation, and atomic temp-file writes powered by `fontc 2.0.1` and `ttf2woff2 0.14.1`.
  - **Pre-export check:** blocks export on missing `.notdef`/`space` (one-click Fix creates both in one undo), missing family/style, clipped ascender/descender metrics, or C1–C9 outline errors, with Show/Fix actions; warns on empty glyphs, missing Unicode, or dangling kerning.
  - **Test in Windows & Browser:** **Project › Test in Windows** temporarily installs the font per-account in `%LOCALAPPDATA%\Microsoft\Windows\Fonts` and `HKCU` (suffixed `" Test"`/`" Uji"`) and removes it automatically on exit or next launch; **Project › Test in browser** opens an offline local preview page with ID/EN pangrams, `A–Z`, `a–z`, `0–9`, stepped sizes, and a free typing box.
- Top bar workspace switchers, save status, search, settings, help, contextual outline actions (Smooth point, Corner point, Straighten, Close contour), Glyph dock category filters (`A`, `a`, `12`, `?!`, box with `⋯` in one row with filled-count tooltips), dock action buttons (Outline, Reference glyph, Components, Spacing, Transform, Point, Selected glyph, Snap), and dialog/tab close buttons use consistent painted icons (minimum 28x28) with localized tooltips, shortcuts, accessibility names, and disabled reasons. Separate Zoom in (Z) and Zoom out (Shift+Z) tools support click, drag-box zoom, Alt reversal, and fixed zoom steps (`Ctrl+=`, `Ctrl+-`, `Ctrl+0`, `Ctrl+Alt+0`, `Ctrl+1/2/3`).
- The Window menu shows or hides each panel and resets the layout. Tab hides the dock on small screens. Tab list, panel visibility, group tabs, collapsed groups and dock width are stored per user in the application settings, never in the UFO.
  - **Five AI features, each with its own switch (`0.6.6`):** **Settings › AI** explains what the in-app engine is for and what each mode means, then lists AI plan (`Ctrl+K`), Ask Tutor (**Help › Ask**), Spacing feedback (**Spacing** tab), Explain finding (**Check** tab), and Guess letters from photo (**Glyph › Import letters from free photo...**), each with what it does, where to open it, and what it sends. Each feature can be turned off on its own; a turned-off feature never sends a request from any screen, and everything that does not need AI keeps working. Spacing feedback and Guess letters from photo need an engine that reads images, so they are refused in subscription CLI mode. Only one AI request runs at a time.
  - **Sample text (`0.6.6`):** the Spacing preview starts with `The quick brown fox jumps over the lazy dog.`, and the Preview strip shrinks the text (never below 16 px) so the whole sentence stays visible.
  - **Letter hints in the Preview (`0.7.0`):** drawn letters appear as thin outlines and undrawn letters as gray text. Hover a letter to see whether it is drawn, not drawn yet, or not in the font yet; click it to open it (a missing letter is added first, as one undo step). The toolbar icons of **Measure** (dividers) and **Ruler** (ruler) are no longer swapped.
  - **One file dialog for Open font and Import SVG (`0.6.7`):** both commands show only the file picker (no project folder picker first), and cancelling it changes nothing. The font picker offers TTF, OTF, TTC and OTC. Cancelling an Open or Save as confirmation no longer changes where Save writes. A finished font import asks before it replaces a project with unsaved changes; if you cancel, your project stays open and the message tells you where the imported UFO was saved.
  - **No "UFO" wording in the app (`0.6.8`):** menus, dialog titles, help and messages say "project" in English and Indonesian. Open font and Import SVG have their own dialog titles ("Choose a font file", "Choose an SVG file"), and the Save as filter is named "Aksera project". Project folders still end in `.ufo` and old projects open and save the same way.
  - **No "UFO" in error messages either (`0.6.9`):** a failed open, save, recovery, import or export no longer shows the font library's own wording; the word becomes "project". A missing project folder says "The project folder was not found. It may have been moved or deleted." next to its location, and a failed open leaves the current document, its location and its unsaved state untouched. Folder names and the `.ufo` suffix are never altered.
  - **Explain texts match the findings (`0.6.10`):** in the Check panel, **Explain** for C3, C5, C6, C7 and C8 used to describe another problem, and C4 left out the contour that crosses itself. Each text now says what its own check tests, in English and Indonesian. The panel and the `run_checks` tool share one name per check, and **Ask AI** about a finding sends the code, the name and the explanation. Check rules, Fix and the tool schema are unchanged.
  - **Command search scrolls (`0.6.11`):** the `Ctrl+K` list fits the window at any size and scrolls to the last command, while the title and the search field stay in place.
  - **AI command-line apps are found, and MCP installs with one click (`0.6.11`):** Claude Code and Codex are detected in the background and the first ready one is selected; when none is ready, **Settings › AI** tells you the next step. **Install in Claude Desktop**, **Install in Claude Code**, and **Install in Codex** register Aksera in those apps without touching their other settings.
  - **Style-consistency check and one-click kerning, as safe drafts (`0.7.0`):** in the **Spacing** dock, **Check consistency** compares glyphs of the same shape family (for example flat capitals, round lowercase, ascenders) against a reference letter you type or the family median, and **Kern pairs** proposes kerning for the selected pair, the pairs in the preview text, or all pairs. All numbers are computed locally by the same engine as **Kern to distance**; the AI only explains and orders them, and its own numbers are ignored. A draft opens a window with a before/after outline preview per row, what would change, and why a row was skipped. Tick the rows you want, then press **Apply**. Nothing changes before that, not even with Auto in Pro, and a draft made before another edit is refused as out of date. Apply is all-or-nothing and one undo step. Asking the AI is optional, can be cancelled, sends only the findings or pairs with their old and new values (no outlines, no file paths), and each feature has its own switch in **Settings › AI**. Rows with no safe automatic fix, such as a glyph that is only too tall, are listed but not changed. After Apply, the status line counts the findings that were fixed and the glyphs that changed (two findings on one glyph read "2 findings fixed by changing 1 glyph").
  - **Style sentence and release package, as safe drafts (`0.8.0`):** in the **Style** dock, **Describe style with a sentence** turns a sentence such as "a bit bolder" into one supported effect and an amount. The AI only picks the effect and the number; the shape is computed locally from the original glyphs, so the preview before/after is exact and the intensity slider is never cumulative. Unsupported wishes are refused in words. Nothing changes before **Apply**; Apply refuses an out-of-date draft, a Pro effect without Pro, and any batch where one glyph would fail, and is one undo step. **Export › Release package** builds a text package (name proposal, short and long description, specimen, license, notes) from real metadata: a missing license reads "not determined", AI claims such as "trademark-free" or "all languages" are dropped, and the specimen only uses characters the font has. Saving never overwrites without your tick, and **Apply name** needs a second confirmation. Each feature has its own switch in **Settings › AI**.
  - **Landing page without "UFO" and with real screenshots (web only, no new app version):** the public page no longer uses the word "UFO" in its text, image descriptions or metadata, and its four flow images (draw, check, import, export) are real captures of Aksera `0.6.9` using the example text `The quick brown fox jumps over the lazy dog.`
- A tracing guide is read at runtime from Windows Segoe UI or Arial. No system font file is bundled or copied into the project.

## Run locally

From this app folder:

```powershell
$env:PATH = 'C:\vektora-tools\mingw64\bin;' + $env:PATH
cargo run --release --locked --offline -p font-editor-app
```

The executable is `target/x86_64-pc-windows-gnu/release/aksera.exe`. PATH changes affect this shell only. A fresh computer needs a compatible Rust toolchain, GNU linker and cached dependencies. Prebuilt executables are published on GitHub Releases.

Settings, practice and recovery live in `%APPDATA%/Aksera` (`%LOCALAPPDATA%/Aksera` if `APPDATA` is empty); application preferences never enter the UFO. If both are empty, the editor shows an error and writes none of these files. A test run may use `--zztest-data` with an isolated directory whose name starts with ZZTest; a relative path is placed under the same base folder, never the working folder. Diagnostic flags require a debug build or the qa feature.

## Verification and scope

Run `cargo test --workspace --locked --offline`, debug and release builds. The library-only compiler probe uses `cargo test -p font-editor-io --features fontc-probe --test fontc_probe --locked --offline`. It compiles exactly three input glyphs and checks the resulting TTF, including the generated .notdef.

The layout targets a 1366x768 minimum size. Test screenshots and reports are kept outside this repository.

Quadratic contours in UFO files are rejected; quadratic curves in opened TTF/OTF files are converted to cubic. Edited outline point identifiers and point metadata are not guaranteed to survive. Batch rename rejects projects containing feature code rather than rewriting that code unsafely. Recovery preserves project data and draft font information, not undo history. OTF export, macOS builds and code signing are not available yet.

## Dependencies

Native dialogs: rfd 0.18.0, MIT. Font compiler: fontc 2.0.1, MIT/Apache-2.0. WOFF2: ttf2woff2 0.14.1. SVG parsing: usvg 0.45.1, Apache-2.0/MIT. Phosphor icons: egui-phosphor 0.15.0, MIT/Apache-2.0. Font reading: skrifa 0.49.0 and read-fonts, MIT/Apache-2.0. Exact dependencies are recorded in Cargo.lock. The core and IO crates do not depend on the GUI. The test font in `tests/fixtures/ofl` is Source Sans 3 under the SIL Open Font License (see `OFL.txt`).

## License

Aksera is released under the MIT License. See `LICENSE`.

Switching Easy/Pro keeps dock group positions stable; advanced tabs reserve their space while hidden in Easy mode.

## Version 0.2.3

Aksera adds an original temporary Ak monogram, icon workspace controls, a save indicator, separate zoom tools, fixed zoom steps and Settings (Ctrl+,). The six main menus keep their text labels. Contextual point actions use four distinct geometry icons with accessible names and disabled explanations.

Settings has General, Appearance, Saving, Canvas and Shortcuts sections with immediate persistence and section resets. Language, theme, interface size, startup behavior, grid snapping, installed guide fonts, point sizes and autosave backups are configurable. Shortcuts can be edited in Pro with collision warnings; Easy shows them read-only. Autosave writes the open project and retains the configured number of application backups; crash recovery remains separate.

Application data migrates from the previous application folder to Aksera by rename, with a staged copy fallback preserving the source. Corrupt settings are copied before initial values are used. Test data remains isolated using `--zztest-data`; migration testing uses marked folders. No UFO is migrated.

Zoom: Z zooms in, Shift+Z zooms out, Alt reverses the tool, and dragging a zoom-in rectangle fits that area. Ctrl+= and Ctrl+- change canvas zoom; Ctrl+0 fits and Ctrl+Alt+0 restores actual size. Ctrl+1 opens Draw and Ctrl+3 opens Font info. Ctrl+2 is reserved for the future Spacing workspace. Measure, live mirror, overshoot overlays, AI and export remain outside this version.

Dialog, panel and tab close controls use a shared drawn cross with localized accessible names and a minimum 28-point target. Close contour keeps its distinct contour icon; Cancel and component removal retain their existing meanings.

The opt-in Phase 2 AI acceptance test requires `AKSERA_REAL_AI_OUT` and fails on provider errors, invalid responses, or unavailable specimen characters. Full validation status is tracked in PR #14.
