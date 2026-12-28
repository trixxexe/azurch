# Azurch

Fast, native Windows file and content searcher written in **Rust** with **GPUI Kit** and direct **NTFS MFT + USN Journal** APIs.

## Download

Grab the ready-to-use Windows binary (`x86_64`) from the [latest GitHub Release](https://github.com/trixxexe/azurch/releases/latest):

- **Binary:** `azurch.exe` (Windows 10/11 x64, portable, no installer required)
- **Checksum:** `azurch.exe.sha256`

Run **as Administrator** for raw NTFS MFT enumeration and real-time USN Journal tailing. Without elevation (or on non-NTFS volumes, Linux, and macOS), Azurch automatically falls back to `jwalk` + `notify`.

## Features

- **NTFS MFT + Incremental USN Journal:** Streams the Master File Table (`FSCTL_ENUM_USN_DATA`), replays only USN Journal deltas on warm restarts, and tails `FSCTL_READ_USN_JOURNAL` in real time. Background stat hydration populates missing sizes and timestamps without stalling searches.
- **Compact Arena Index:** Flat `FileEntry` records, packed UTF-8 name arena with compaction, and `(volume_idx, frn)` map for O(1) live updates and atomic snapshot persistence (`azurch.idx`).
- **Query Engine:** Substring, exact phrase, regex, fuzzy matching, boolean `AND` / `OR` / `NOT`, extension/size/date/path filters, preset tabs, and parallel SIMD (`memchr::memmem` + `memmap2` + `rayon`) content search.
- **Native UI (`gpui-kit`):**
  - Locked 4-surface dark palette (`#0B0C0E` / `#121418` / `#1A1D24` / `#232732`) plus Obsidian, Nord Slate, and Fluent Light themes
  - Monochrome vector icons from [Vadivam (`icons.d2studio.dev`)](http://icons.d2studio.dev) on a strict 4px grid
  - `Segoe UI Variable` / `Inter` for UI chrome and `Cascadia Mono` / `JetBrains Mono` for paths, sizes, timestamps, IDs, and shortcuts
  - Virtualized `uniform_list` results table and 4-column lazy-loaded Media Grid
  - Multi-tab search, folder scoping, pinned items, frecency ranking, Quick Look modal (`F3`), draggable preview pane, on-demand SHA-256 (capped at 256 MB, cancellable), and Restart Manager file-lock inspection
  - Native Windows dark titlebar (`DWMWA_USE_IMMERSIVE_DARK_MODE`), single-instance guard, `Alt+Space` global hotkey, system tray icon, and optional startup registry toggle

## Query Syntax

| Syntax | Example | Description |
| --- | --- | --- |
| Space (`AND`) | `cargo toml` | Match all terms |
| `\|` or `OR` | `ext:rs \| ext:toml` | Match either group |
| `!` (`NOT`) | `!target !node_modules` | Exclude matching term |
| `"..."` | `"main.rs"` | Exact phrase match |
| `ext:` | `ext:rs;toml;md` | Filter by file extension |
| `size:` | `size:>10mb`, `size:512b..4kb`, `size:>=1gb` | Filter by file size |
| `dm:` | `dm:today`, `dm:yesterday`, `dm:7d`, `dm:2h` | Filter by modified time |
| `path:` / `parent:` | `path:src` | Match full path (case-insensitive) |
| `file:` / `folder:` / `empty:` | `empty:` | Filter by entry kind |
| `~` / `fz:` | `~mnrs` | Fuzzy subsequence match |
| `/regex/` | `/(alpha\|beta)\.rs/` | Regular expression (respects `Aa` toggle) |
| `content:` / `c:` | `content:"TODO"` | Async parallel content search |

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Alt+Space` | Summon Azurch window (Windows global hotkey) |
| `Ctrl+K` | Focus search input |
| `↑` / `↓` | Move selection |
| `Enter` | Open selected file or folder |
| `Ctrl+Enter` | Reveal in containing folder |
| `F3` | Toggle Quick Look modal |
| `Ctrl+P` | Toggle preview pane |
| `Ctrl+T` / `Ctrl+W` | New / close search tab |
| `Ctrl+E` | Export current results to CSV |
| `Ctrl+Shift+C` | Copy visible paths (up to 500) |
| `Esc` | Close Quick Look / syntax popover / clear query |

## Architecture

```text
crates/
├── azurch-core/        # Index arena, NTFS MFT/USN, jwalk/notify fallback, query engine, SIMD content search, atomic snapshots
├── azurch-win32/       # Shell verbs, Restart Manager file locks, DWM dark titlebar, hotkey, single-instance, tray, startup registry
└── azurch-ui/          # Modular GPUI Kit desktop UI (<300 lines per file)
    ├── assets/icons/   # Vendored Vadivam monochrome SVGs (MIT)
    └── src/
        ├── theme.rs    # Locked 4-surface palette, UI/mono fonts, middle_truncate_path
        ├── state.rs    # Shared UI types & helpers
        ├── widgets.rs  # Flat toolbar, icon, segmented controls, row helpers
        ├── actions.rs  # Search & content-search orchestration
        ├── preview_actions.rs  # Async preview, pinned items, cancellable SHA-256 & locks
        ├── shell_actions.rs    # File actions, CSV export, settings mutations
        ├── events.rs   # Tab lifecycle & engine event polling
        ├── keyboard.rs # Shortcut handling
        └── views/      # header, sidebar, search_bar, results, media_grid, preview, quick_look, settings
```

## Configuration & Data Paths

- **Settings:** `%APPDATA%\Azurch\settings.json` (Linux: `~/.config/Azurch/settings.json`)
- **Index Snapshot:** `%LOCALAPPDATA%\Azurch\azurch.idx` (Linux: `~/.cache/Azurch/azurch.idx`)

## Building from Source

Requires Rust (`stable`, edition 2024).

```powershell
# Windows release binary
cargo build --release -p azurch-ui
# Output: target\release\azurch.exe
```

On Linux (Ubuntu/Debian), install GPUI system dependencies first:

```bash
sudo apt-get install -y libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libfontconfig1-dev libvulkan-dev
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p azurch-core -p azurch-ui --lib --bins
```

## Credits & License

- Dual-licensed under **MIT OR Apache-2.0**.
- UI icons from **Vadivam** by Praveen Juge via [`@icons-d2/svg`](http://icons.d2studio.dev) (MIT License — see [`crates/azurch-ui/assets/icons/LICENSE.md`](crates/azurch-ui/assets/icons/LICENSE.md)).
