# Azurch (Azure Search)

An ultra-fast, native Windows file & content searcher built in **Rust** with **GPUI Kit** (120fps GPU-accelerated UI, inspired by [Argus](https://github.com/Ray-lea/Argus)) and direct **NTFS MFT + USN Journal** Win32 APIs.

## Highlights

- **Instant NTFS MFT Indexing**: Streams the Master File Table (`FSCTL_ENUM_USN_DATA`) on fixed NTFS volumes to index millions of files in seconds.
- **Zero-Idle-CPU USN Journal Watcher**: Tails `FSCTL_READ_USN_JOURNAL` in real time so creates, deletes, and renames appear immediately.
- **Compact Arena Memory Model**: Flat `FileEntry` records + packed UTF-8 name arena + FRN hash map (~32 bytes per entry metadata, zero per-file heap allocations).
- **Everything-Style Query Syntax**:
  - Space = `AND`, `|` = `OR`, `!` = `NOT`, `"exact phrase"`
  - `ext:rs;toml;md` — filter by extensions
  - `size:>10mb`, `size:100kb..5mb` — filter by file size
  - `dm:today`, `dm:7d` — filter by modified date
  - `path:src\` — match parent path
  - `file:` / `folder:` / `empty:` — type filters
  - `/regex/` — regular expression matching
  - `content:"TODO"` or `c:fn\ main` — parallel SIMD (`memchr::memmem` + `memmap2` + `rayon`) content search
- **120fps Argus-Inspired GPUI Kit UI**: Obsidian dark theme with Azure accents, virtualized `uniform_list`, live split preview pane, SHA-256 inspector, and `Alt+Space` global hotkey.
- **Cross-Platform Fallback**: Uses `jwalk` + `notify` on Linux/macOS or non-NTFS volumes.

## Building on Windows

```powershell
cargo build --release
```

Run as Administrator for raw NTFS MFT + USN Journal access (automatically falls back to `jwalk` + `notify` if not elevated).
