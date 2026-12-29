//! The texts of the user interface.

pub struct Texts {
    pub all_files: &'static str,
}

pub fn text() -> &'static Texts {
    &Texts {
        all_files: "All files",
    }
}
