# Changelog

## 0.3.0 - 2026-12-31

### New

- **Preview of Markdown and HTML:** Ctrl+Shift+P, or "Preview" in the menu "View", shows headings, lists, tables, quotes, links and colored code as they are meant, also for text that is not saved yet. Text can be selected and copied there. Pictures are only named, and nothing is loaded from the internet.
- **Paste as Markdown:** Ctrl+Shift+V keeps headings, lists, links, tables, quotes and code of what was copied from a website, a forum, a chatbot or a document, and writes them as Markdown. The usual paste still inserts only the text.
- **Mica:** on Windows 11, the wallpaper shines softly through the title bar, the menu, the toolbar and the tabs. The text keeps its solid background. It can be switched off in the settings under "Appearance", and it follows the transparency effects of Windows.
- **Brightness and contrast:** the background of the text can be brighter or darker, and its colors can have more or less contrast, both in percent in the settings under "Appearance". When the background changes, the colors adapt, so that the text stays as readable as before.
- **Size of the toolbar:** its symbols can have 50 to 200 % of their former size, in the settings under "Appearance". They are now larger by default, at 125 %.

### Improved

- **Text size:** 12 points instead of 11, unless you have chosen another one.
- **Line on the selected tab:** also there while only one tab is open.

## 0.2.1 - 2026-12-30

### New

- **Text beside the preview in the scroll bar:** while the mouse is over the small picture, a little window shows the text of that place in readable letters, without scrolling there.

## 0.2.0 - 2026-12-30

### New

- **Wildcards when finding and replacing:** with the new button `*?` in the find bar, `*` stands for any text within a line and `?` for one character. Together with "Whole words", both stay within a word, so that `foo*` finds all words that begin with `foo`. `\*` and `\?` find the characters themselves.
- **Preview of the text in the scroll bar:** a small picture of the whole file in its colors, as in Kate. It shows which part is visible and where matches of the search are, and a click or drag scrolls there. It can be switched off in the settings under "Text area", and narrow windows keep the usual scroll bar.

### Improved

- **Windows without the focus look different:** the title, the bars and their symbols become paler, and the selection, the marked tab and the visible part in the preview turn gray instead of having the accent color.
- **"Toggle comment":** gray in the menu if the type of file has no comments, and with the keys, the status bar says so. It now works in Markdown, and on an empty line it begins a comment.

### Fixed

- **Crash of "Toggle comment":** it happened with several lines that began with different kinds of spaces, for example in text from a website.
- **Comments in CSS:** "Toggle comment" writes `/* */` in `.css` files, where `//` has no effect. SCSS, Less and Sass are now a language of their own and keep `//`.
- **Comments in HTML and XML:** lines that already contain comments can be commented out and back without breaking them.
- **Comments in batch files:** "Toggle comment" writes `rem` instead of `::`, which causes errors within parentheses. It removes both.
- **Documentation comments:** "Toggle comment" no longer takes the first two characters away from `///` and `//!`.
- **Black or white edges while resizing:** when the window grows faster than it can be painted, the new area now has the background color of the theme.

## 0.1.0 - 2026-12-30

### New

- **Text and code editor for Windows 11:** tabs, highlighting for 36 languages, folding, several cursors, block selection, bookmarks, word completion and `.editorconfig`, in English and German.
- **Fast start:** the window is there about 50 ms after the start, and usually within a quarter of a second under full processor load. Another start opens its files in the existing window and brings that to the front.
- **Finding and replacing:** results while typing, with regular expressions, and in the selection only.
- **Encodings and large files:** UTF-8, UTF-16 and 12 older encodings, and files up to about 1 GB that show their beginning at once.
- **Sharp text:** subpixel text in the whole program with the same narrow filter, hinting and weight as the profile "Sharp" of Trusty Task Man. It follows the ClearType settings of Windows, and on Linux those of Fontconfig.
- **Scroll bars that stay visible:** always there at full width while there is something to scroll, in the text, in the settings and in long menus. The horizontal one covers the widest line of the whole file.
- **Recovery:** text that was not saved survives a crash.
- **Look:** dark and light mode of Windows, high contrast, four color schemes, a classic and a compact layout, own toolbar buttons and shortcuts.
- **Setup and portable zip:** installs for one user without administrator rights or for all users, updates and removes itself, also without a window.
- **Linux:** compiles and runs on Wayland and X11. There are no packages yet.
- **"Edit with rWrite" in Explorer:** an optional entry in the context menu of text files, also for batch files, which have no "Open with" there. It is chosen in the setup or in the settings.
- **File types in the settings:** an installed rWrite can be offered for text files or not at any time, with a way to the default apps of Windows.
- **Tabs:** a middle click on the free space of the tab bar reopens the last closed tab. New tabs open next to the current one or at the end, as chosen in the settings.

### Improved

- **Dark theme:** the text is white and the syntax colors are brighter, so that they are easier to read.
- **Tabs:** the selected one has the color of the text and an outline, and with several tabs also a line in the accent color. The others are darker than the area around them.
- **Moving the window:** also by the free space of the menu bar, toolbar, tab bar and status bar.
- **Line of the cursor:** its highlight goes across the whole window.
- **Line numbers:** the empty column for bookmarks is gone. A bookmarked line has a colored number.
- **Typing in very large files:** a change near the beginning no longer counts all lines behind it again.

### Fixed

- **Two equal entries in the menu "New" of Explorer:** when rWrite was the default for several types of files, all of them were called "Text document". Now Windows names them by their ending.
- **Batch, registry and VBScript files:** rWrite is no longer listed as a possible default app for them, so that a double click cannot stop running them by mistake.
- **Typing while a file loads:** what was typed no longer disappears when the file is there.
- **Changes of other programs:** rWrite also asks before overwriting when a restored text is older than the file, and when another program has created the file in the meantime, even while it is being saved.
- **Recovery copies:** if they cannot be written, rWrite tries again and asks before closing. Copies of the last session are deleted only when there are new ones, and never because their list cannot be read or sessions were turned off.
- **Reopening files at the start:** also works without "Open files in the existing window".
- **Files that cannot be replaced:** if writing into them fails, the old content comes back.
- **Binary files:** saving no longer changes them before "Edit anyway" is chosen.
- **UTF-16 without BOM:** stays without one.
- **Save as:** also removes trailing spaces and adds the final line break if the settings say so.
- **Check for updates by hand:** shows a newer version also when the automatic check is off.
- **Invisible scroll bars:** the background of the text was drawn over them.
- **Last line without word wrap:** the horizontal scroll bar no longer covers it.
- **White flash at the start:** the window is painted before Windows shows it.
- **Menus inside menus:** while one was open, the first menu did not react to the mouse any more.
- **Menus and the mouse:** the highlight follows the mouse at once at every level, also beside an open submenu. Submenus open sooner and reliably, stay open on the diagonal way to them, and a resting mouse no longer undoes the arrow keys in the menu bar.
- **Rough borders:** buttons, lists and fields have one even border on whole pixels, without a brighter piece at the top or bottom.
- **Pale Courier New:** fonts with hair-thin strokes are now about as strong as other fonts, like in other Windows programs.
- **Several monitors:** text uses the ClearType settings of the monitor that shows the window, and has no colored edges on monitors that stand upright. Changed settings apply at once.
- **Selected text with high contrast:** no edges in the color of the text below.
