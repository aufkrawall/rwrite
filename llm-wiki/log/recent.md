# Recent log

- 2026-12-29: First complete version: editor, setup, portable zip, Linux shell.
- 2026-12-29: A review before 0.1.0 found ways to lose text; all are fixed and have tests in `src/app/bench.rs`, `files.rs`, `store.rs` and `encoding.rs`. Rules since then: `Tab::has_unsaved_text` decides what must not be lost, `Expected` says what may be overwritten, a tab is read-only until its file is there, and a recovery copy counts only once it was written.

## Open points

- Moving the window was reported as sometimes laggy; the cause is not known. With own copies moved by another process, everything was even at 144 Hz: 0.5 ms per move, no missed refresh, the same with 20 busy processes, with the swap chain and with GDI, and while the refreshes of the monitor were counted. Not checked: a real drag with the mouse, where Windows runs its own message loop.
- Screen readers get no text yet. egui can deliver the tree; the Windows shell would have to pass it on.
- Linux: no spell checking, no packages, text scaling of the desktop is not read.
- The update check needs the repository `aufkrawall/rwrite` with a release on GitHub. Until then it finds nothing.
- The files are not signed.
