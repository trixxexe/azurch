# Azurch (Azure Search)

A native, GPU-accelerated Windows file & content searcher built in **Rust** with **GPUI Kit** and direct **NTFS MFT + USN Journal** Win32 APIs.

## Features

- **NTFS MFT + Incremental USN Journal:** Streams the Master File Table (`FSCTL_ENUM_USN_DATA`), replays only USN Journal deltas on warm restarts, and tails `FSCTL_READ_USN_JOURNAL` in real time.
- **Compact Arena Index:** Flat `FileEntry` records + packed UTF-8 name arena + FRN hash map with zero per-file heap allocations.
- **Everything-Style Query Engine:**
  - `AND` (space), `OR` (`|`), `NOT` (`!`), `"exact phrase"`
  - `ext:rs;toml;md`, `size:>10mb`, `dm:today` / `dm:7d`, `path:src`, `file:` / `folder:` / `empty:`
  - `~term` / `fz:term` — fuzzy subsequence matching
  - `/regex/` — regular expression matching
  - `content:"TODO"` / `c:fn\ main` — async parallel SIMD (`memchr::memmem` + `memmap2` + `rayon`) content search
- **120fps GPUI Kit Interface:**
  - Multi-tab search (`Ctrl+T` / `Ctrl+W`), folder scoping, pinned items, and frecency ranking
  - Virtualized `uniform_list` + Media Grid thumbnail view + Quick Look modal (`F3`)
  - Draggable preview splitter with 167ms cubic ease-out animation, image thumbnails, SHA-256, and Windows Restart Manager file lock detection
  - 4 themes (`Azure Dark`, `Obsidian`, `Nord Slate`, `Fluent Light`), UI scale (`80%–140%`), and row density customization
  - Native Windows `Alt+Space` global hotkey, single-instance guard, and `Shell_NotifyIconW` system tray

## Building

```powershell
cargo build --release
```

Run as Administrator on Windows for raw NTFS MFT + USN Journal access (automatically falls back to `jwalk` + `notify` when not elevated).
