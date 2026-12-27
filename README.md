# Everything Else

**Fast, lightweight, native Windows desktop file search coded in Rust by [NE Tech](https://netech.win/everything-else).**

**Website:** https://netech.win/everything-else · **Discord:** https://discord.gg/2R55b3Xr7B

![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20(x64)-0071E3?style=flat-square)
![Language](https://img.shields.io/badge/language-Rust-DEA584?style=flat-square)
![UI](https://img.shields.io/badge/UI-Native%20Win32-1D4ED8?style=flat-square)
![License](https://img.shields.io/badge/license-MIT-10B981?style=flat-square)

---

## Download

Get the latest release from **[GitHub Releases](https://github.com/LoneWalkerh/Everything-Else/releases/latest)**:

| Edition | File | Notes |
| --- | --- | --- |
| **Windows Installer** | `EverythingElseSetup-1.0.0.exe` | Standard Inno Setup wizard with Start Menu / Desktop shortcuts and Windows Uninstall support |
| **Portable Edition** | `EverythingElse-1.0.0-portable.zip` | Standalone `EverythingElse.exe` (~2.0 MB) — no installation required |

---

## Features

- **Native Win32 UI** — Built directly on Windows Common Controls (`SysListView32` in `LVS_OWNERDATA` virtual mode, `SHGetFileInfoW` shell icons, `NM_CUSTOMDRAW` match highlighting) with zero Electron, Chromium, or WebView2.
- **Persistent Compact Index** — Stores filenames in a contiguous UTF-8 `name_arena`, unique parent paths in a `dir_arena`, and 18-byte packed `FileEntry` records, persisted to `%LOCALAPPDATA%\NE Tech\Everything Else\index.bin`.
- **Fast Multithreaded Scanning & Search** — Uses NTFS MFT enumeration (`FSCTL_ENUM_USN_DATA`) when volume access is available, falling back seamlessly to parallel `FindFirstFileExW` (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`). Searches run in parallel via `rayon` with keystroke-level cancellation.
- **Real-Time Monitoring** — Tracks file and folder creations, deletions, renames, and modifications via `ReadDirectoryChangesW` with 120 ms burst debouncing.
- **Light & Dark Mode** — Full theming across title bar (`DWMWA_USE_IMMERSIVE_DARK_MODE`), menu bar, search bar, filter buttons, column headers, virtual list, and status bar (`Ctrl+D`).
- **Private & Offline** — Zero telemetry, zero ads, zero network requests.

---

## Query Syntax

| Operator | Example | Description |
| --- | --- | --- |
| `space` (AND) | `report 2026` | Matches entries containing all terms |
| `\|` (OR) | `.png \| .jpg` | Matches either term |
| `!` (NOT) | `test !node_modules` | Excludes matching entries |
| `"..."` | `"Everything Else"` | Exact phrase match |
| `*` / `?` | `*.rs` | Wildcard matching |
| `ext:` | `ext:rs;toml;md` | Filter by file extensions |
| `file:` / `folder:` | `folder: src` | Restrict to files or folders |
| `size:` | `size:>10mb`, `size:1kb..5mb` | Filter by file size |
| `dm:` | `dm:today`, `dm:>2026-01-01` | Filter by date modified |
| `path:` / `regex:` | `regex:^ZTest\.cs` | Match full path or regular expression |

---

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+F` / `Ctrl+L` | Focus and select search bar |
| `Down` | Move focus from search bar to results |
| `Enter` / Double-click | Open selected file or folder |
| `Ctrl+Enter` | Open containing folder in Explorer |
| `Ctrl+C` / `Ctrl+Shift+C` | Copy full path(s) to clipboard |
| `Alt+Enter` | Open Windows File Properties |
| `Del` | Move selected item(s) to Recycle Bin |
| `Ctrl+D` | Toggle Light / Dark mode |
| `Ctrl+I` / `Ctrl+B` / `Ctrl+U` / `Ctrl+R` | Toggle Case / Whole Word / Path / Regex |
| `F5` / `Ctrl+F5` | Refresh search / Rebuild index |

---

## Building from Source

### Prerequisites
- Rust toolchain (`rustc` & `cargo` 1.75+)
- Windows 10/11 SDK with MSVC build tools

```powershell
git clone https://github.com/LoneWalkerh/Everything-Else.git
cd Everything-Else
cargo build --release
.\target\release\EverythingElse.exe
```

### Tests & Benchmarks
```powershell
cargo test --release
```

### Building the Installer
Install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and compile `installer\EverythingElse.iss` after `cargo build --release`.

---

## License

MIT License — Copyright (c) 2026 **NE Tech**. See [LICENSE](LICENSE).
