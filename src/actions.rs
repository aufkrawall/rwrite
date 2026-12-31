//! Everything that menus, the toolbar and shortcuts can do.

use egui::{Key, Modifiers};

macro_rules! actions {
    ($($action:ident $id:literal $keys:literal)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Action { $($action),* }

        impl Action {
            pub const ALL: &[Self] = &[$(Self::$action),*];

            /// The name in the settings file.
            pub fn id(self) -> &'static str {
                match self { $(Self::$action => $id),* }
            }

            /// Several ones are separated by spaces.
            fn default_keys(self) -> &'static str {
                match self { $(Self::$action => $keys),* }
            }
        }
    };
}

actions! {
    New "new" "Ctrl+N Ctrl+T"
    NewWindow "new-window" "Ctrl+Shift+N"
    Open "open" "Ctrl+O"
    Save "save" "Ctrl+S"
    SaveAs "save-as" "Ctrl+Shift+S"
    SaveAll "save-all" "Ctrl+Alt+S"
    Reload "reload" ""
    Print "print" "Ctrl+P"
    CopyPath "copy-path" ""
    ShowInFolder "show-in-folder" ""
    CloseTab "close-tab" "Ctrl+W Ctrl+F4"
    CloseOthers "close-others" ""
    ReopenTab "reopen-tab" "Ctrl+Shift+T"
    Quit "quit" "Ctrl+Q"
    Undo "undo" "Ctrl+Z Alt+Backspace"
    Redo "redo" "Ctrl+Y Ctrl+Shift+Z"
    Cut "cut" "Ctrl+X Shift+Delete"
    Copy "copy" "Ctrl+C Ctrl+Insert"
    Paste "paste" "Ctrl+V Shift+Insert"
    PasteMarkdown "paste-as-markdown" "Ctrl+Shift+V"
    SelectAll "select-all" "Ctrl+A"
    Find "find" "Ctrl+F"
    Replace "replace" "Ctrl+H Ctrl+R"
    FindNext "find-next" "F3"
    FindPrevious "find-previous" "Shift+F3"
    GoToLine "go-to-line" "Ctrl+G"
    AddNextOccurrence "add-next-occurrence" "Ctrl+D"
    SelectOccurrences "select-occurrences" "Ctrl+Shift+L"
    AddCaretAbove "add-caret-above" "Ctrl+Alt+ArrowUp"
    AddCaretBelow "add-caret-below" "Ctrl+Alt+ArrowDown"
    SelectLine "select-line" "Ctrl+L"
    DuplicateLines "duplicate-lines" "Ctrl+Shift+D"
    DeleteLines "delete-lines" "Ctrl+Shift+K"
    MoveLinesUp "move-lines-up" "Alt+ArrowUp Ctrl+Shift+ArrowUp"
    MoveLinesDown "move-lines-down" "Alt+ArrowDown Ctrl+Shift+ArrowDown"
    JoinLines "join-lines" "Ctrl+J"
    Indent "indent" ""
    Outdent "outdent" ""
    ToggleComment "toggle-comment" "Ctrl+Slash"
    SortLines "sort-lines" ""
    SortLinesDescending "sort-lines-descending" ""
    RemoveDuplicateLines "remove-duplicate-lines" ""
    RemoveEmptyLines "remove-empty-lines" ""
    TrimTrailing "trim-trailing-spaces" ""
    Uppercase "uppercase" "Ctrl+Shift+U"
    Lowercase "lowercase" "Ctrl+U"
    Capitalize "capitalize" ""
    TabsToSpaces "tabs-to-spaces" ""
    SpacesToTabs "spaces-to-tabs" ""
    InsertDateTime "insert-date-time" "F5"
    CompleteWord "complete-word" "Ctrl+Space"
    GoToBracket "go-to-bracket" "Ctrl+B"
    ToggleBookmark "toggle-bookmark" "Ctrl+F2"
    NextBookmark "next-bookmark" "F2"
    PreviousBookmark "previous-bookmark" "Shift+F2"
    ClearBookmarks "clear-bookmarks" ""
    ToggleFold "toggle-fold" "Ctrl+M"
    FoldAll "fold-all" ""
    UnfoldAll "unfold-all" ""
    ToggleWrap "word-wrap" "Alt+Z"
    ToggleLineNumbers "line-numbers" ""
    ToggleWhitespace "whitespace" ""
    Preview "preview" "Ctrl+Shift+P"
    ZoomIn "zoom-in" "Ctrl+Plus"
    ZoomOut "zoom-out" "Ctrl+Minus"
    ZoomReset "zoom-reset" "Ctrl+0"
    FullScreen "full-screen" "F11 Alt+Enter"
    AlwaysOnTop "always-on-top" ""
    ToggleToolbar "toolbar" ""
    ToggleStatusBar "status-bar" ""
    NextTab "next-tab" "Ctrl+Tab Ctrl+PageDown"
    PreviousTab "previous-tab" "Ctrl+Shift+Tab Ctrl+PageUp"
    ReadOnly "read-only" ""
    SpellCheck "spell-check" "F7"
    Statistics "statistics" ""
    Settings "settings" "Ctrl+Comma"
    About "about" "F1"
}

impl Action {
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|action| action.id() == id)
    }
}

/// A key together with Ctrl, Shift and Alt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Shortcut {
    pub fn new(key: Key, modifiers: Modifiers) -> Self {
        Self {
            key,
            ctrl: modifiers.command || modifiers.ctrl,
            shift: modifiers.shift,
            alt: modifiers.alt,
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').collect();
        let key = Key::from_name(parts.pop()?)?;
        let mut shortcut = Self::new(key, Modifiers::NONE);
        for part in parts {
            match part {
                "Ctrl" => shortcut.ctrl = true,
                "Shift" => shortcut.shift = true,
                "Alt" => shortcut.alt = true,
                _ => return None,
            }
        }
        Some(shortcut)
    }

    /// In the form that [`Self::parse`] reads.
    pub fn to_text(self) -> String {
        let mut text = String::new();
        for (is_on, name) in [
            (self.ctrl, "Ctrl+"),
            (self.shift, "Shift+"),
            (self.alt, "Alt+"),
        ] {
            if is_on {
                text.push_str(name);
            }
        }
        // Not `symbol_or_name`, whose signs `from_name` does not always know.
        text.push_str(self.key.name());
        text
    }

    /// Whether it can be used without getting in the way of typing.
    pub fn is_sensible(self) -> bool {
        let name = self.key.name();
        let is_function_key = name.len() > 1
            && name.starts_with('F')
            && name[1..].bytes().all(|b| b.is_ascii_digit());
        self.ctrl || self.alt || is_function_key
    }
}

/// Which keys do what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcuts(Vec<(Action, Vec<Shortcut>)>);

impl Default for Shortcuts {
    fn default() -> Self {
        Self(
            Action::ALL
                .iter()
                .map(|action| (*action, Self::default_for(*action)))
                .collect(),
        )
    }
}

impl Shortcuts {
    pub fn default_for(action: Action) -> Vec<Shortcut> {
        parse_list(action.default_keys())
    }

    pub fn of(&self, action: Action) -> &[Shortcut] {
        let entry = self.0.iter().find(|(other, _)| *other == action);
        entry.map_or(&[], |(_, keys)| keys)
    }

    pub fn action(&self, shortcut: Shortcut) -> Option<Action> {
        let entry = self.0.iter().find(|(_, keys)| keys.contains(&shortcut));
        entry.map(|(action, _)| *action)
    }

    /// Takes the keys away from other actions.
    pub fn set(&mut self, action: Action, new: Vec<Shortcut>) {
        for (other, keys) in &mut self.0 {
            if *other == action {
                keys.clone_from(&new);
            } else {
                keys.retain(|key| !new.contains(key));
            }
        }
    }

    /// The ones that differ from the defaults, for the settings file.
    pub fn changed(&self) -> impl Iterator<Item = (Action, String)> {
        self.0
            .iter()
            .filter(|(action, keys)| *keys != Self::default_for(*action))
            .map(|(action, keys)| {
                let keys: Vec<String> = keys.iter().map(|key| key.to_text()).collect();
                (*action, keys.join(" "))
            })
    }

    /// Reads one entry of the settings file.
    pub fn read(&mut self, action: Action, keys: &str) {
        if let Some(entry) = self.0.iter_mut().find(|(other, _)| *other == action) {
            entry.1 = parse_list(keys);
        }
    }
}

fn parse_list(keys: &str) -> Vec<Shortcut> {
    keys.split_whitespace()
        .filter_map(Shortcut::parse)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_unique() {
        let mut seen = std::collections::HashMap::new();
        for action in Action::ALL {
            let keys = Shortcuts::default_for(*action);
            let expected = action.default_keys().split_whitespace().count();
            assert_eq!(keys.len(), expected, "{action:?}");
            assert_eq!(Action::from_id(action.id()), Some(*action));
            for key in keys {
                assert_eq!(Shortcut::parse(&key.to_text()), Some(key));
                assert!(key.is_sensible() || key.shift, "{action:?}");
                assert_eq!(
                    seen.insert(key, action),
                    None,
                    "{action:?} {}",
                    key.to_text()
                );
            }
        }
    }

    #[test]
    fn a_key_has_only_one_action() {
        let mut shortcuts = Shortcuts::default();
        let key = Shortcut::parse("Ctrl+S").expect("valid");
        shortcuts.set(Action::Find, vec![key]);
        assert_eq!(shortcuts.action(key), Some(Action::Find));
        assert_eq!(shortcuts.of(Action::Save), []);
        let changed: Vec<_> = shortcuts.changed().collect();
        assert_eq!(changed.len(), 2);
        let mut read = Shortcuts::default();
        for (action, keys) in changed {
            read.read(action, &keys);
        }
        assert_eq!(read, shortcuts);
    }
}
