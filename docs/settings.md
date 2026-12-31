# Settings

Everything can be changed in the program with Ctrl+, and takes effect at once. This page is for those who want to edit the file or copy it to another PC.

| | Installed | Portable |
| --- | --- | --- |
| Settings and own [languages](languages.md) | `%APPDATA%\rWrite` | `data` beside the program |
| Window position, recent files, recovery copies | `%LOCALAPPDATA%\rWrite` | `data` beside the program |

rWrite is portable when a file `portable.txt` is beside the program. On Linux, the folders are `~/.config/rwrite` and `~/.local/state/rwrite`.

`settings.ini` has only the values that differ from the defaults, one per line, such as `font-size = 14`. rWrite reads it at the start.

| Name | Default | Meaning |
| --- | --- | --- |
| `language` | system | `system`, `en` or `de` |
| `theme` | system | `system`, `light` or `dark` |
| `colors` | standard | Colors of the text: `standard`, `soft`, `warm` or `clear` |
| `background-brightness` | 100 | Brightness of the background of the text in percent, from 0 to 200. The text keeps its contrast, as far as black and white allow it |
| `text-contrast` | 100 | Contrast of the text and its colors in percent, from 50 to 200 |
| `mica` | on | The wallpaper shines through the bars at the top. Needs Windows 11 22H2 with transparency effects |
| `compact` | off | Tabs in the title bar and no toolbar |
| `toolbar` | on | Show the toolbar |
| `toolbar-buttons` | see below | Names of actions, separated by spaces. A vertical bar makes a gap |
| `toolbar-size` | 125 | Size of the symbols in the toolbar in percent, from 50 to 200 |
| `status-bar` | on | Show the status bar |
| `always-show-tabs` | off | Show the tabs also with only one file |
| `new-tabs` | next | Where new tabs open: `next` to the current one, or at the `end` of the tab bar |
| `font` |  | Name, number in the file, and file of the font, separated by vertical bars. Best chosen in the settings |
| `font-size` | 12 | In points |
| `line-spacing` | 1.2 | Height of a line, as a multiple of the font |
| `word-wrap` | on | Continue long lines in the next row |
| `line-numbers` | on |  |
| `show-whitespace` | off | Show spaces and tabs |
| `indentation-guides` | on | Thin lines for each level of indentation |
| `highlight-line` | on | Highlight the line with the cursor |
| `highlight-occurrences` | on | Highlight other places with the selected word |
| `folding-arrows` | on | Arrows for folding beside the line numbers |
| `mark-changes` | on | Mark changed lines beside the line numbers |
| `minimap` | on | A small picture of the whole text as the scroll bar. Narrow windows have the usual one |
| `scroll-past-end` | off | Scroll until the last line is at the top |
| `smooth-scrolling` | on |  |
| `ruler` | 0 | A vertical line after this many characters. 0 is off |
| `tab-width` | 4 |  |
| `indentation-width` | 4 |  |
| `indent-with-tabs` | off |  |
| `detect-indentation` | on | Take the indentation from the file |
| `auto-indent` | on | A new line begins below the one before |
| `auto-close-brackets` | off |  |
| `spell-check` | off |  |
| `spell-check-languages` |  | Such as `en-US de-DE`. Empty means the languages of Windows |
| `trim-trailing-spaces` | off | Remove spaces at the end of lines when saving |
| `final-line-break` | off | End files with a line break when saving |
| `new-file-encoding` | UTF-8 |  |
| `new-file-line-ending` | CRLF | `CRLF`, `LF` or `CR`. The default on Linux is `LF` |
| `restore-session` | off | Open the files of the last time again, also if every start has a window of its own |
| `one-window` | on | Open files in the existing window |
| `stay-in-background` | off | Keep running without a window after closing, to open even faster |
| `check-for-updates` | on | Ask GitHub once a day for the number of the latest version |

An [`.editorconfig`](https://editorconfig.org) file in the folder of a document takes precedence for indentation, encoding, line endings and trailing spaces.

## Actions and shortcuts

`shortcut.<action>` sets the shortcuts of an action, several separated by spaces, such as `shortcut.save = Ctrl+S F2`. An empty value removes them. The same names are used for `toolbar-buttons`.

| Action | Default |
| --- | --- |
| `new` | Ctrl+N, Ctrl+T |
| `new-window` | Ctrl+Shift+N |
| `open` | Ctrl+O |
| `save` | Ctrl+S |
| `save-as` | Ctrl+Shift+S |
| `save-all` | Ctrl+Alt+S |
| `reload` |  |
| `print` | Ctrl+P |
| `copy-path` |  |
| `show-in-folder` |  |
| `close-tab` | Ctrl+W, Ctrl+F4 |
| `close-others` |  |
| `reopen-tab` | Ctrl+Shift+T |
| `quit` | Ctrl+Q |
| `undo` | Ctrl+Z, Alt+Backspace |
| `redo` | Ctrl+Y, Ctrl+Shift+Z |
| `cut` | Ctrl+X, Shift+Delete |
| `copy` | Ctrl+C, Ctrl+Insert |
| `paste` | Ctrl+V, Shift+Insert |
| `paste-as-markdown` | Ctrl+Shift+V |
| `select-all` | Ctrl+A |
| `find` | Ctrl+F |
| `replace` | Ctrl+H, Ctrl+R |
| `find-next` | F3 |
| `find-previous` | Shift+F3 |
| `go-to-line` | Ctrl+G |
| `add-next-occurrence` | Ctrl+D |
| `select-occurrences` | Ctrl+Shift+L |
| `add-caret-above` | Ctrl+Alt+Up |
| `add-caret-below` | Ctrl+Alt+Down |
| `select-line` | Ctrl+L |
| `duplicate-lines` | Ctrl+Shift+D |
| `delete-lines` | Ctrl+Shift+K |
| `move-lines-up` | Alt+Up, Ctrl+Shift+Up |
| `move-lines-down` | Alt+Down, Ctrl+Shift+Down |
| `join-lines` | Ctrl+J |
| `indent` |  |
| `outdent` |  |
| `toggle-comment` | Ctrl+Slash |
| `sort-lines` |  |
| `sort-lines-descending` |  |
| `remove-duplicate-lines` |  |
| `remove-empty-lines` |  |
| `trim-trailing-spaces` |  |
| `uppercase` | Ctrl+Shift+U |
| `lowercase` | Ctrl+U |
| `capitalize` |  |
| `tabs-to-spaces` |  |
| `spaces-to-tabs` |  |
| `insert-date-time` | F5 |
| `complete-word` | Ctrl+Space |
| `go-to-bracket` | Ctrl+B |
| `toggle-bookmark` | Ctrl+F2 |
| `next-bookmark` | F2 |
| `previous-bookmark` | Shift+F2 |
| `clear-bookmarks` |  |
| `toggle-fold` | Ctrl+M |
| `fold-all` |  |
| `unfold-all` |  |
| `word-wrap` | Alt+Z |
| `line-numbers` |  |
| `whitespace` |  |
| `preview` | Ctrl+Shift+P |
| `zoom-in` | Ctrl+Plus |
| `zoom-out` | Ctrl+Minus |
| `zoom-reset` | Ctrl+0 |
| `full-screen` | F11, Alt+Enter |
| `always-on-top` |  |
| `toolbar` |  |
| `status-bar` |  |
| `next-tab` | Ctrl+Tab, Ctrl+PageDown |
| `previous-tab` | Ctrl+Shift+Tab, Ctrl+PageUp |
| `read-only` |  |
| `spell-check` | F7 |
| `statistics` |  |
| `settings` | Ctrl+Comma |
| `about` | F1 |

## Command line

`rwrite [--new-window] [--goto=LINE:COLUMN] [FILE...]`

- `--new-window` opens a window of its own, even if there is one.
- `--goto=120:5` is for the next file. `file.txt:120:5` does the same.
- After `--`, everything is a file.
