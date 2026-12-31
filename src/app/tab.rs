//! One open text.

use std::{path::PathBuf, sync::Arc, time::Instant};

use super::{
    editorconfig::Rules,
    files::{Expected, SaveRequest, Stamp},
    reader::Reader,
    store::SavedTab,
};
use crate::{
    editor::{Editor, Options},
    i18n::text,
    settings::Settings,
    text::encoding::{Encoding, LineEnding},
};

/// Where to go once the file is there.
#[derive(Clone, Debug, Default)]
pub enum Target {
    #[default]
    Start,
    /// Line and column.
    Line(usize, usize),
    /// Anchor, head and the first line on the screen.
    View(usize, usize, usize),
}

pub struct Loading {
    /// Ends the loading when it is dropped.
    pub _wanted: Arc<()>,
    pub percent: u8,
    pub target: Target,
    /// The file is known already, and only its new content is wanted.
    pub reload: bool,
    /// Of the text when loading began.
    pub version: u64,
}

/// Something to tell about the file. It is shown above the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    DoesNotExist,
    ChangedOnDisk,
    DeletedOnDisk,
    MixedEndings,
    Lossy,
    Binary,
    CannotLoad(String),
    CannotSave(String),
    NoPermission,
}

pub struct Tab {
    pub id: u64,
    pub editor: Editor,
    /// The preview, while it is there instead of the text.
    pub reader: Option<Box<Reader>>,
    pub path: Option<PathBuf>,
    /// For the name of a text without a file.
    pub number: usize,
    pub encoding: Encoding,
    pub line_ending: LineEnding,
    /// The encoding or the line endings were changed.
    pub format_changed: bool,
    /// `None` if there is no file yet.
    pub stamp: Option<Stamp>,
    /// The file is not a text, so writing it would destroy it.
    pub binary: bool,
    pub rules: Rules,
    /// The syntax, if it was chosen by hand. Empty for plain text.
    pub language: Option<String>,
    pub loading: Option<Loading>,
    pub saving: bool,
    pub notices: Vec<Notice>,
    /// The version of the text in the recovery folder.
    pub kept: Option<u64>,
    /// When the text is written there next.
    pub keep_at: Option<Instant>,
}

impl Tab {
    pub fn new(id: u64, number: usize, settings: &Settings) -> Self {
        let mut tab = Self {
            id,
            editor: Editor::new("".into()),
            reader: None,
            path: None,
            number,
            encoding: settings.new_encoding,
            line_ending: settings.new_line_ending,
            format_changed: false,
            stamp: None,
            binary: false,
            rules: Rules::default(),
            language: None,
            loading: None,
            saving: false,
            notices: Vec::new(),
            kept: None,
            keep_at: None,
        };
        tab.set_options(settings);
        tab
    }

    /// Sets how the text is indented, from the settings and from `.editorconfig`.
    pub fn set_options(&mut self, settings: &Settings) {
        let rules = &self.rules;
        self.editor.options = Options {
            tab_width: rules.tab_width.unwrap_or(settings.tab_width),
            indent_width: rules.indent_width.unwrap_or(settings.indent_width),
            indent_with_tabs: rules.indent_with_tabs.unwrap_or(settings.indent_with_tabs),
            auto_indent: settings.auto_indent,
            auto_close: settings.auto_close,
        };
        let is_known = rules.indent_with_tabs.is_some() || rules.indent_width.is_some();
        if settings.detect_indentation && !is_known {
            self.editor.detect_indentation();
        }
    }

    pub fn name(&self) -> String {
        match self.path.as_ref().and_then(|path| path.file_name()) {
            Some(name) => name.to_string_lossy().into_owned(),
            None if self.number < 2 => text().untitled.to_owned(),
            None => format!("{} {}", text().untitled, self.number),
        }
    }

    pub fn is_modified(&self) -> bool {
        self.editor.document.is_modified() || self.format_changed
    }

    /// Whether closing the tab would lose something. Before a file is there, nothing can be
    /// typed. While it is read again, the old text still counts.
    pub fn has_unsaved_text(&self) -> bool {
        self.is_modified() && self.loading.as_ref().is_none_or(|loading| loading.reload)
    }

    /// A binary file that the user did not want to edit. It must stay as it is.
    pub fn is_protected(&self) -> bool {
        self.binary && self.editor.read_only && !self.editor.document.is_modified()
    }

    /// What is done to a text before it is saved.
    pub fn clean_up(&mut self, rules: &Rules, settings: &Settings) {
        if self.editor.read_only {
            return;
        }
        if rules.trim_trailing.unwrap_or(settings.trim_trailing) {
            self.editor.trim_trailing();
        }
        if rules.final_line_break.unwrap_or(settings.final_line_break) {
            self.editor.add_final_line_break();
        }
    }

    /// An empty text without a name. Another file can take its place.
    pub fn is_unused(&self) -> bool {
        self.path.is_none()
            && self.editor.buffer().is_empty()
            && !self.editor.document.can_undo()
            && !self.editor.document.can_redo()
            && self.notices.is_empty()
    }

    pub fn notify(&mut self, notice: Notice) {
        self.dismiss(&notice);
        self.notices.push(notice);
    }

    pub fn dismiss(&mut self, notice: &Notice) {
        let kind = std::mem::discriminant(notice);
        self.notices
            .retain(|other| std::mem::discriminant(other) != kind);
    }

    /// For the recovery folder and for the next start.
    pub fn saved_tab(&self) -> SavedTab {
        let primary = self.editor.primary();
        SavedTab {
            path: self.path.clone(),
            number: self.number,
            encoding: self.encoding,
            line_ending: self.line_ending,
            anchor: primary.anchor,
            head: primary.head,
            top_line: self.editor.view.top_line(),
            language: self.language.clone(),
            text: self.has_unsaved_text().then(|| format!("{}.txt", self.id)),
            stamp: self.stamp,
        }
    }

    pub fn save_request(&self, path: PathBuf) -> SaveRequest {
        let is_same = self.path.as_ref() == Some(&path);
        SaveRequest {
            path,
            buffer: self.editor.buffer().clone(),
            state: self.editor.document.state(),
            encoding: self.encoding,
            line_ending: self.line_ending,
            // The dialog has asked before another file is overwritten.
            expected: match self.stamp {
                _ if !is_same => Expected::Anything,
                Some(stamp) => Expected::Version(stamp),
                None => Expected::Missing,
            },
            allow_loss: false,
        }
    }
}
