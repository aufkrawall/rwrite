# Changelog

## Unreleased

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

### Improved

- **Dark theme:** the text is white and the syntax colors are brighter, so that they are easier to read.
- **Tabs:** the selected one has the color of the text and an outline, and with several tabs also a line in the accent color. The others are darker than the area around them.
- **Moving the window:** also by the free space of the menu bar, toolbar, tab bar and status bar.
- **Line of the cursor:** its highlight goes across the whole window.
- **Line numbers:** the empty column for bookmarks is gone. A bookmarked line has a colored number.
- **Typing in very large files:** a change near the beginning no longer counts all lines behind it again.

### Fixed

- **Invisible scroll bars:** the background of the text was drawn over them.
- **Last line without word wrap:** the horizontal scroll bar no longer covers it.
- **White flash at the start:** the window is painted before Windows shows it.
- **Menus inside menus:** while one was open, the first menu did not react to the mouse any more.
- **Rough borders:** buttons, lists and fields have one even border on whole pixels, without a brighter piece at the top or bottom.
- **Pale Courier New:** fonts with hair-thin strokes are now about as strong as other fonts, like in other Windows programs.
- **Several monitors:** text uses the ClearType settings of the monitor that shows the window, and has no colored edges on monitors that stand upright. Changed settings apply at once.
- **Selected text with high contrast:** no edges in the color of the text below.
