# Building

## Windows

You need Python 3.11 or newer and Rust with the LLVM toolchain. Visual Studio and the Windows SDK are not needed.

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnullvm --profile minimal --component clippy --component rustfmt --force-non-host
python build.py
```

The program, the setup and the portable zip are in `dist/` afterwards.

| Command | |
| --- | --- |
| `python build.py --test` | Runs the tests |
| `python build.py --lint` | Checks the format and runs Clippy |
| `python tools/pictures.py <folder> +stable-x86_64-pc-windows-gnullvm` | Draws all parts of the program as PNG files, without a window |
| `python tools/measure.py dist/rwrite.exe` | Measures the start and the memory |

With `RWRITE_TRACE=<file>`, the program writes to that file how long each step of the start took.

### Setup without a window

| Argument | |
| --- | --- |
| `/S` | No window. The exit code is 0 on success |
| `--this-user`, `--all-users` | For whom to install. Without it, an existing installation is updated where it is |
| `--open-with`, `--no-open-with` | Offer rWrite in "Open with" and "Default apps" |
| `--edit-menu`, `--no-edit-menu` | "Edit with rWrite" in the context menu of Explorer |
| `--desktop`, `--no-desktop` | Shortcut on the desktop |

An installed `rwrite.exe --uninstall /S` removes itself, and with `--delete-settings` also the settings and recovery files of this user. If it was installed for all users, add `--all-users`.

`rwrite.exe --file-types` with one of `--open-with`, `--no-open-with`, `--edit-menu` or `--no-edit-menu` changes only that for an installed program.

## Linux

`python build.py` compiles the program to `target/release/rwrite`. It runs on Wayland and X11 and uses programs of the desktop: `kdialog` or `zenity` for file dialogs, `fc-match` for fonts, `gdbus` for the dark mode, `xdg-open` for links and `lp` for printing.
