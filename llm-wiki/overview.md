# Overview

## Decisions

- **Own Win32 shell instead of eframe on Windows.** eframe brings about 145 crates (counted in a sibling project), this about 60. It also gives full control over the start, the foreground and the title bar. Linux uses eframe from the same fork behind the same interface.
- **`windows` instead of own declarations.** Hand-written COM tables need guessed signatures and `transmute`. The crate has only declarations and removes that class of unsafe code.
- **Menus and dialogs are drawn with egui** in the style of Windows 11, so they look right in dark mode and work on Linux. File, print and folder dialogs are those of the system.
- **The setup is the program itself** with the documents appended by `build.py`.
- **No bundled fonts:** the fonts of the system are read at the start, fallback fonts only when a character needs them.

## Layers

| Folder | Content |
| --- | --- |
| `src/text/` | Text buffer, undo, encodings, search. No user interface |
| `src/syntax/` | Highlighting and folding |
| `src/editor/` | Cursors, commands, layout and painting of the text area |
| `src/ui/` | Theme, icons, menus, dialogs, settings page |
| `src/platform/` | Window, dialogs, clipboard, printing. `win/` has all unsafe code |
| `src/setup/` | Installer and uninstaller |
