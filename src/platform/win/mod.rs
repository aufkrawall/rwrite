//! Windows. Only the modules in this folder may use unsafe code, see `llm-wiki/unsafe.md`.

mod clipboard;
mod dialogs;
mod instance;
mod keyboard;
mod present;
pub mod registry;
mod shell;
mod spelling;
mod system;
mod window;

pub use instance::pass_on;
pub use shell::run;
pub use spelling::{SpellChecker, spelling_languages};
pub use system::*;

use windows::core::HSTRING;

fn wide(text: &str) -> HSTRING {
    HSTRING::from(text)
}
