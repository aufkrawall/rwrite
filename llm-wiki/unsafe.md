# Unsafe code

`unsafe_code` is denied for the crate. Exceptions exist only in `src/platform/win/`, where each module states its reason in `#![expect(unsafe_code, reason = "...")]` and each block has a `SAFETY:` comment. `python build.py --lint` checks both.

| Module | Blocks | Why |
| --- | --- | --- |
| `clipboard.rs` | 5 | Text and HTML on the clipboard |
| `dialogs.rs` | 13 | Dialogs for files and printing, and the printing itself |
| `install.rs` | 3 | Folders and shortcuts for the setup |
| `instance.rs` | 4 | Passes files to the running program and brings it to the front |
| `present.rs` | 21 | Shows the finished picture: GDI first, then Direct3D 11, with DirectComposition for Mica. One `transmute` for a function that is loaded late |
| `registry.rs` | 4 | Reads and writes values |
| `spelling.rs` | 7 | Windows' spell checking |
| `system.rs` | 21 | Theme, monitors, fonts, starting programs, replacing files |
| `window.rs` | 56 | Window class, messages, size, cursor, text input |

134 in total on 2026-12-31. All of them call functions of Windows; none is there for speed. `keyboard.rs`, `shell.rs` and the whole Linux part have none.

Avoided on purpose: fonts are read by safe code instead of DirectWrite, the update check uses `curl.exe` from Windows instead of WinHTTP, and the setup deletes its running program through `cmd.exe`.
