# Azurch

Fast, native Windows file searcher and dual-pane **File Manager** written in **Rust** with **GPUI Kit** and direct **NTFS MFT + USN Journal** APIs.

## Install & Download

Grab the latest release from [GitHub Releases](https://github.com/trixxexe/azurch/releases/latest):

- **Windows Installer:** `Azurch-Setup-x64.exe` (Inno Setup, per-user by default with no UAC friction, Start Menu & optional Desktop shortcut, optional **"Open in Azurch"** Explorer folder menu, clean upgrade/uninstall over a running tray instance)
- **Portable ZIP:** `azurch-portable-x64.zip` (standalone `azurch.exe`, no installer required)
- **Checksums:** `.sha256` files for every release artifact

Package manager manifest templates are also included in:
- **Scoop:** [`scoop/azurch.json`](scoop/azurch.json)
- **Winget:** [`winget/trixxexe.Azurch.yaml`](winget/trixxexe.Azurch.yaml)

Run **as Administrator** (or click **Run as Admin** in the header / **Relaunch as Admin** in Settings) for raw NTFS MFT enumeration and real-time USN Journal tailing. Without elevation, Azurch keeps cached snapshots live and automatically scans **all mounted drives (`C:\`, `D:\`, etc.) in parallel** using `jwalk` + `notify`.

## Features

- **Blazing-Fast Search Engine:**
  - Direct NTFS MFT streaming (`FSCTL_ENUM_USN_DATA`), incremental USN Journal catch-up on warm restarts, and live `FSCTL_READ_USN_JOURNAL` tailing
  - Zero-allocation SIMD (`memchr`/`memchr2`) query matching, deferred parent-chain exclusion checks, and parallel `rayon` + `memmap2` content search
  - **No-Syntax Filter Pills:** 1-click **Drive** pills (`All`, `C:\`, `D:\`, …), **Modified** pills (`Any`, `Today`, `7d`, `30d`), and **Size** pills (`Any`, `>1MB`, `>100MB`, `>1GB`)
  - Preset tabs (`All`, `Files`, `Folders`, `Code`, `Docs`, `Media`, `Archives`), multi-tab search, pinned items, and frecency ranking
- **Built-In File Manager (`Files` page):**
  - **Dual-Pane Split View** (`Ctrl+D`) with virtualized `uniform_list` and category-tinted icons
  - **Drag & Drop** between dual panes and onto sidebar **Quick Access** folders or **Drives**
  - **Quick Access Sidebar:** Clickable `Desktop`, `Downloads`, `Documents`, `Pictures`, and `Videos` shortcuts + live disk usage bars
  - **Editable & Segment-Clickable Breadcrumb Path Bar**
  - **Full File Operations:** New Folder (`Ctrl+Shift+N`), New File, Rename (`F2`), **Bulk Rename** (select 2+ items + `F2`: Find/Replace, Prefix/Suffix, Sequential Numbering with live preview), Copy/Cut/Paste, **Undo (`Ctrl+Z`)** for move & rename, Compress to ZIP / Extract Here, Move to Trash, and **Folder Size calculation** (`Sizes` toolbar button or context menu)
- **Native Windows 11 Desktop Polish:**
  - Custom GPUI titlebar with drag region & minimize/maximize/close controls
  - Real Windows 11 **Mica** / **Acrylic** / **Solid** backdrop modes + optional **Windows System Accent** color
  - Smooth 140ms ease-out animations for sidebar collapse, preview pane, Quick Look, context menu, syntax popover, and toast notifications
  - Embedded multi-size `azurch.ico` + version/product metadata via `winresource`
  - Single-instance **IPC (`WM_COPYDATA`)** so Explorer's **"Open in Azurch"** forwards folders straight to the running tray instance
  - **System Tray** icon with right-click menu (**Show / Hide**, **Rebuild Index**, **Quit**), **Close to Tray** (default On), **Alt+Space** global summon hotkey, and **In-App Update Checker**
- **Rich Preview & Inspection:**
  - Scrollable Preview pane (60ms debounced while holding arrow keys) with line-numbered text previews, 512-byte hex+ASCII binary dump fallback, async folder size, image dimensions (`W × H`), Quick Look modal (`F3`), cancellable SHA-256 (capped at 256 MB), and Restart Manager file-lock inspection with confirmed **End Process**
- **Right-Click Context Menu** (both Search & File Manager): Open, Browse in Files, Reveal in Explorer, Open With…, Open in Terminal, Copy Path, Copy Image, Rename, Copy, Cut, Paste Here, Compress to ZIP / Extract Here, Pin/Unpin, Properties, Calculate Folder Sizes, Check Locks, Move to Trash.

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
| `Ctrl+Click` / `Shift+Click` / `Ctrl+A` | Multi-select items (Search & File Manager) |
| `Enter` | Open selected file or navigate into folder |
| `Ctrl+Enter` | Reveal in containing folder |
| `F3` | Toggle Quick Look modal |
| `Ctrl+P` | Toggle preview pane |
| `Ctrl+T` / `Ctrl+W` | New / close search tab |
| `Ctrl+E` | Export results (or multi-selection) to CSV |
| `Ctrl+Shift+C` | Copy visible paths (up to 500) |
| `Ctrl+D` | Toggle dual-pane split view (File Manager) |
| `Ctrl+Shift+N` | New Folder (File Manager) |
| `F2` | Rename / **Bulk Rename** (when 2+ items selected) |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / Cut / Paste (File Manager) |
| `Ctrl+Z` | Undo last Move or Rename (File Manager) |
| `Delete` | Move selected item to Recycle Bin (File Manager) |
| `Backspace` | Go up one folder (File Manager) |
| `Alt+←` / `Alt+→` | Back / Forward history (File Manager) |
| `Esc` | Close modal / context menu / path bar / clear query |

## Configuration & Data Paths

- **Settings:** `%APPDATA%\Azurch\settings.json` (Linux: `~/.config/Azurch/settings.json`)
- **Index Snapshot:** `%LOCALAPPDATA%\Azurch\azurch.idx` (Linux: `~/.cache/Azurch/azurch.idx`)
- **Crash Log:** `%LOCALAPPDATA%\Azurch\crash.log`

## Building from Source

Requires Rust (`stable`, edition 2024) with MSVC Build Tools + Windows 10/11 SDK on Windows.

```powershell
# Windows release binary (embeds azurch.ico & metadata)
cargo build --release -p azurch-ui
# Output: target\release\azurch.exe

# Build Inno Setup installer (requires Inno Setup 6)
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installer\azurch.iss
# Output: target\installer\Azurch-Setup-x64.exe
```

## License

Dual-licensed under **MIT OR Apache-2.0**.
UI icons adapted from monochrome 24×24 stroke sets (see [`crates/azurch-ui/assets/icons/LICENSE.md`](crates/azurch-ui/assets/icons/LICENSE.md)).
