# Overview

## Decisions

- **Own Win32 shell instead of eframe on Windows.** eframe brings about 145 crates (counted in a sibling project), this about 60. It also gives full control over the start, the foreground and the title bar. Linux uses eframe from the same fork behind the same interface.
- **`windows` instead of own declarations.** Hand-written COM tables need guessed signatures and `transmute`. The crate has only declarations and removes that class of unsafe code.
- **Menus and dialogs are drawn with egui** in the style of Windows 11, so they look right in dark mode and work on Linux. File, print and folder dialogs are those of the system.
- **The setup is the program itself** with the documents appended by `build.py`.
- **No bundled fonts:** the fonts of the system are read at the start, fallback fonts only when a character needs them.
- **Text looks like "Sharp" in Trusty Task Man** (`crates/tm-ui/src/{theme,fonts}.rs` there): `LcdFilter::LIGHT`, harder hinting, dark gamma × 0.72, light contrast − 0.5, Segoe UI Variable at `opsz` 10.5. The values are in `src/ui/theme.rs` (`apply`) and `src/ui/fonts.rs` (`tweak`). Subpixel mode only if the system has it on, not in remote sessions, not on monitors that stand upright, and not across monitors with different settings. Compared on 2026-12-29 with a copy of the code of Trusty Task Man: 728 combinations of 13 fonts, sizes, scales and themes gave identical pixels, and 637 the same letter spacing as DirectWrite. Against DirectWrite itself, letters are 5 to 12 % lighter, which is the choice of "Sharp". Courier New was 25 % lighter, because Windows draws hair-thin fonts stronger; such fonts are drawn a second time with `THIN_FONT_BOOST`. MS Gothic and SimSun differ at small sizes, where Windows uses the bitmaps inside those fonts.

## Layers

| Folder | Content |
| --- | --- |
| `src/text/` | Text buffer, undo, encodings, search. No user interface |
| `src/syntax/` | Highlighting and folding, `languages.txt` |
| `src/editor/` | Cursors, commands, layout and painting of the text area |
| `src/markup/` | Reads Markdown and HTML into a list of blocks, and writes Markdown. No user interface |
| `src/ui/` | Theme, icons, controls, menus, fonts |
| `src/app/` | The program: tabs, files, recovery, bars, dialogs, settings page. `bench.rs` runs all of it in tests, without a window |
| `src/platform/` | Window, dialogs, clipboard, printing. `win/` has all unsafe code, `unix.rs` has none |
| `src/setup/` | Installer and uninstaller, only on Windows |

The program gets `Event`s from the shell and gives `Command`s back, which run after the frame. Slow work runs on threads that send a `Job`.

## Measured

2026-12-29, release build, 16 threads, with `tools/measure.py`: window shown after 46 ms, with 16 busy processes after 52 ms. While a large build of another project was running too, it was 56 ms and about 250 ms (one start took 4.6 s while a disk search was also running). `main` to window took about 45 ms in all traced runs; the rest is Windows loading the process at normal priority, before `begin_fast_start` can raise it. Fewer or delayed DLL imports would be the next thing to try. Memory: 12.7 MB private memory, 42 MB working set. A 1 GB file shows its beginning at once, is complete after about 4 s and needs about its own size in memory. The program has 5.3 MB, of which 0.8 MB is own code; most of the rest is the text and drawing code of the fork.

## The preview in the scroll bar

`src/editor/minimap.rs` draws the whole text into one texture. Rules that keep typing and starting fast: nothing in the frame that shows new text, afterwards at most about 3 ms per frame for the colors and 3 ms for the picture, and nothing at all once it is up to date. Long texts are sampled, one line per pixel. With word wrap, the number of rows per line is an estimate from its length, because the real layout of all lines is too slow. On 2026-12-30, before the first rule, a letter took 6 to 10 ms instead of 2.3 ms in the test bench. The text that appears beside it under the mouse (`Editor::paint_preview`) uses the rows of the editor and only draws them smaller.

## The preview of Markdown and HTML

`src/app/reader.rs` lays out the blocks from `src/markup/` once per width, size and version of the text, and then only draws what is visible. On 2026-12-31, in the test bench, a text of 200 KB opened in 36 ms and followed a resize in 16 ms; with 1 MB, the most it takes, it was 144 and 75 ms. Actions that change the text are off while it is shown, and actions that show a place in the text close it (`needs_text`).

`write::markdown` reads each line again after writing it. If the marks do not give the same styles, such as for a word that is only partly bold, it uses elements of HTML instead. `python tools/clipboard.py` checks the clipboard with one of its own, so that of the user stays as it is.

## The look without the focus

`Theme::without_focus` derives the pale colors, and `App::restyle` uses them for everything, so controls need no code of their own. The title bar of Windows does not get paler by itself, because the program sets the color of its text.

## Mica

`Theme::with_mica` makes the bars at the top transparent, and `App::frame` gives everything below them a color from a whole pixel on. `Window::set_mica` asks Windows for the material. `DwmEnableBlurBehindWindow` with an empty region makes it respect the opacity of the pixels, also those of GDI, so Mica is there in the first picture; extending the frame into the window would show the buttons of Windows behind the own ones.

Where Windows knows Mica, the swap chain always goes through DirectComposition, also while Mica is off. A version that used an ordinary swap chain then could not switch Mica on again: its last picture stayed behind the new one (2026-12-31). What GDI has drawn before stays below as well and is cleared once. `dcomp.dll` is loaded with the swap chain, after the start.

## Showing the window

A window that was never painted is white, and Windows can show that for a moment. So the window stays cloaked until `UpdateWindow` has painted it (`Window::uncover`), and the shell must not be borrowed while the window is shown, or its paint messages are lost. The gap is too short to see it in every start: put a pause of 150 ms behind the end of the cloak and look at the screen. Before the fix, every start was white then.

## Resizing the window

Windows shows a larger window before there is a picture of that size. Three things together keep black and white edges away: the background color of the swap chain, filling new parts in `WM_ERASEBKGND`, and a window class without `CS_HREDRAW` and `CS_VREDRAW`. The last two look needless once the swap chain is there, but they are not: on 2026-12-30 a build that had only the background color then showed the edges again, and it was not smoother.

## Testing a real window

Start a copy beside a `portable.txt`, always with `--new-window`, and talk only to windows of that process. Without it, the copy passes its files to the rWrite that the user has open and ends, and a search by window class finds the window of the user.
