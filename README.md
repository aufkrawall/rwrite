# rWrite

A small, fast text and code editor for Windows 11, in the spirit of KWrite: more than Notepad, less than an IDE.

![rWrite in dark mode with three tabs and the bar for replacing](docs/images/dark.png)

![rWrite in light mode with tabs in the title bar](docs/images/light.png)

## What it does

- **Opens at once.** The window is there about 50 ms after the start, and usually within a quarter of a second when all processor cores are busy. Another start opens the file in the existing window and brings it to the front.
- **Stays small.** One program file without installation requirements, about 13 MB of memory of its own.
- **Edits code:** highlighting for 37 languages, folding, several cursors, block selection, comments, indentation, bookmarks, matching brackets, a preview of the whole file in the scroll bar, word completion with Ctrl+Space, `.editorconfig`.
- **Shows Markdown and HTML** as they are meant, and pastes text from websites, forums and chatbots with its headings, lists, links and tables. The preview loads nothing from the internet.
- **Finds and replaces** while you type, also parts of words and in any case. If you want, only whole words, only the same case, only in the selection, with the wildcards `*` and `?`, or with regular expressions.
- **Knows your files:** UTF-8, UTF-16 and 12 older encodings, all line endings, files up to about 1 GB. It tells you before anything would get lost.
- **Keeps your text.** Unsaved text survives a crash. Saving never leaves a half-written file. If another program has changed a file, rWrite notices.
- **Looks like Windows 11** in dark and light mode, with Mica, your accent color, high contrast themes, text scaling and full use by keyboard.
- **Is yours to arrange:** classic layout or tabs in the title bar, four color schemes with adjustable brightness and contrast, own toolbar buttons and shortcuts. English and German.

It has no telemetry. Once a day it asks GitHub for the number of the latest version; you can switch that off in the settings. It never downloads anything by itself.

## Install

Get the files from the [releases](https://github.com/aufkrawall/rwrite/releases).

- **Setup:** `rwrite-<version>-windows-x64-setup.exe` installs for you alone without administrator rights, or for all users. Run it again to update. To remove rWrite, use Windows' list of installed apps.
- **Portable:** unpack `rwrite-<version>-windows-x64-portable.zip` anywhere. Settings stay in that folder.

The files are not signed, so Windows SmartScreen may warn you at the first start. Each one comes with a `.sha256` file to check the download.

rWrite is made for Windows 11 x64. There are no Linux packages yet, but it compiles and runs there, see [building](docs/building.md).

## Good to know

| Keys | |
| --- | --- |
| Ctrl+F, F3, Shift+F3 | Find, next match, previous match |
| Ctrl+D, Ctrl+Shift+L | Add the next occurrence of the selection, or all of them |
| Alt+drag, Ctrl+Alt+Up/Down | Select a block, or add cursors above and below |
| Alt+Up/Down | Move lines |
| Ctrl+Shift+D, Ctrl+Shift+K | Duplicate or delete lines |
| Ctrl+/ (Ctrl+# on German keyboards) | Comment on and off |
| Ctrl+Tab, Ctrl+Shift+T | Next tab, reopen a closed tab |
| Ctrl+Shift+P | Preview of Markdown and HTML on and off |
| Ctrl+Shift+V | Paste what was copied from a website or a chat as Markdown |
| Middle click on a tab, or beside the tabs | Close it, or reopen a closed tab |
| Ctrl+, | Settings, with all shortcuts |

From a command line, `rwrite file.txt:120:5` opens a file at line 120, column 5.

More: [settings file and command line](docs/settings.md), [own languages](docs/languages.md), [building](docs/building.md).

## Known gaps

- Screen readers do not get the text yet.
- On Linux, spell checking is missing.

## License

[MIT](LICENSE). Built with [egui](https://github.com/emilk/egui) from the fork [egui-clearcpu](https://github.com/aufkrawall/egui-clearcpu), which draws sharp text without a graphics card. All other included software is listed in `THIRD-PARTY-LICENSES.txt`, which comes with every download.
