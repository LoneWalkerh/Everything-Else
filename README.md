# Everything Else

**Developer / Manufacturer:** NE Tech  
**Platform:** Windows (x64)  
**Language:** 100% Rust (Native Win32 UI)

**Everything Else** is a native, ultra-fast, lightweight Windows desktop file search application developed by **NE Tech** and inspired by Everything by Voidtools.

## Features

- **Native Win32 UI**: Built directly on Windows Common Controls (`SysListView32` virtual list, `SHGetFileInfoW` system icons, `NM_CUSTOMDRAW` bold match highlighting, `msctls_statusbar32`), with zero Electron, Chromium, or web views.
- **Persistent Compact Index**: Stores unique directories in a string pool and filenames in contiguous UTF-8 arenas, persisted to `%LOCALAPPDATA%\NE Tech\Everything Else\index.bin` for near-instant startup.
- **Multithreaded Scanning & Search**: Uses `FindFirstFileExW` (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`) with `rayon` work-stealing across all local drives, plus parallel search and sort with keystroke-level cancellation.
- **Real-Time Filesystem Monitoring**: Uses `ReadDirectoryChangesW` (`notify`) to detect file/folder creation, deletion, renaming, and modification.
- **Rich Query Syntax**:
  - Partial filenames, multiple keywords (AND), `"exact phrase"`, `|` (OR), `!` (NOT)
  - Wildcards (`*.rs`, `test_*`), Regular expressions (`regex:...` or `Ctrl+R`)
  - Filters: `file:`, `folder:`, `ext:rs;toml`, `size:>10mb`, `dm:today`, `dm:thisweek`, `dm:>2026-01-01`, `path:...`
- **Light & Dark Mode**: Toggle via `View -> Dark Mode` or `Ctrl+D`.
- **Keyboard-First Workflow**:
  - `Ctrl+F` / `Ctrl+L`: Focus search bar
  - `Down`: Jump from search bar to results
  - `Enter` / Double-Click: Open selected file/folder
  - `Ctrl+Enter`: Open containing folder in Explorer
  - `Ctrl+C` / `Ctrl+Shift+C`: Copy full path(s)
  - `Alt+Enter`: File Properties
  - `Del`: Move to Recycle Bin
  - `F5` / `Ctrl+F5`: Refresh / Rebuild Index

## Building

### Prerequisites
- Rust toolchain (`rustc` & `cargo` 1.75+)
- Windows 10/11 SDK / MSVC build tools

### Debug Build
```powershell
cargo build
```

### Optimized Release Build
```powershell
cargo build --release
```
The compiled executable will be at `target\release\EverythingElse.exe`.

### Running Tests & Benchmarks
```powershell
cargo test --release
```

### Building the Installer
Install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and compile `installer\EverythingElse.iss` after building `cargo build --release`.
