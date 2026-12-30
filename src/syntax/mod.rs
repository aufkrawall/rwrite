//! Which parts of a text get which color.
//!
//! Languages are described in `languages.txt` and, in the same format, in files of the user.

mod highlighter;
mod lexer;

use std::{collections::HashMap, path::Path, sync::Arc, sync::OnceLock};

pub use highlighter::Highlighter;
pub use lexer::{Span, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Comment,
    String,
    Escape,
    Number,
    Keyword,
    Type,
    Function,
    Constant,
    Preprocessor,
    Variable,
    Key,
    Tag,
    Heading,
    Strong,
    Emphasis,
    Code,
    Link,
    Added,
    Removed,
    Warning,
    Error,
}

/// Languages that need more than comments, strings and words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    Plain,
    Markup,
    Css,
    Keys,
    Ini,
    Markdown,
    Diff,
    Log,
}

#[derive(Debug)]
struct Quote {
    open: String,
    close: String,
    escape: Option<char>,
    multiline: bool,
    /// Only for one character, because `'` also starts other things.
    char: bool,
}

#[derive(Debug)]
struct Block {
    open: String,
    close: String,
    nested: bool,
}

#[derive(Debug, Default)]
pub struct Language {
    pub name: String,
    kind: Kind,
    ignore_case: bool,
    comments: Vec<String>,
    blocks: Vec<Block>,
    quotes: Vec<Quote>,
    words: HashMap<String, Style>,
    variables: Vec<String>,
    attributes: Vec<(String, String)>,
    preprocessor: Option<String>,
    /// Belong to words in addition to letters, digits and `_`.
    word_chars: Vec<char>,
    /// A line that ends with this is followed by an indented one.
    pub indent_after: Option<char>,
    /// The language needs tabs.
    pub tabs: bool,
}

impl Language {
    /// What comments out a line.
    pub fn line_comment(&self) -> Option<&str> {
        self.comments.first().map(String::as_str)
    }

    pub fn has_comments(&self) -> bool {
        !self.comments.is_empty() || !self.blocks.is_empty()
    }

    /// The length of the mark that comments out a line with this content.
    pub fn commented_out(&self, content: &str) -> Option<usize> {
        let is_mark = |(index, mark): (usize, &String)| {
            let head = content.get(..mark.len())?;
            let is_same = head == mark || self.ignore_case && head.eq_ignore_ascii_case(mark);
            let next = content[mark.len()..].chars().next();
            let is_free = if mark.ends_with(crate::text::regex::is_word) {
                !next.is_some_and(crate::text::regex::is_word) // `remark` is no `rem`
            } else if mark == "//" {
                !matches!(next, Some('/' | '!')) // documentation, or a line of slashes
            } else {
                // `#include` in assembly and `#[Attribute]` in PHP are no comments.
                index == 0 || 1 < mark.len() || next.is_none_or(char::is_whitespace)
            };
            (is_same && is_free).then_some(mark.len())
        };
        self.comments.iter().enumerate().find_map(is_mark)
    }

    pub fn block_comment(&self) -> Option<(&str, &str)> {
        let block = self.blocks.first()?;
        Some((&block.open, &block.close))
    }

    /// Mostly sentences, and not a program or data.
    pub fn is_prose(&self) -> bool {
        self.kind == Kind::Markdown
    }

    fn is_word(&self, char: char) -> bool {
        crate::text::regex::is_word(char) || self.word_chars.contains(&char)
    }

    fn parse(name: &str, lines: &str) -> Self {
        let mut language = Self {
            name: name.to_owned(),
            ..Self::default()
        };
        for (key, value) in entries(lines) {
            let mut parts = value.split_whitespace();
            match key {
                "ignore case" => language.ignore_case = true,
                "tabs" => language.tabs = true,
                "comment" => language.comments = parts.map(str::to_owned).collect(),
                "block" => {
                    if let (Some(open), Some(close)) = (parts.next(), parts.next()) {
                        language.blocks.push(Block {
                            open: open.to_owned(),
                            close: close.to_owned(),
                            nested: parts.next() == Some("nested"),
                        });
                    }
                }
                "string" => {
                    if let (Some(open), Some(close)) = (parts.next(), parts.next()) {
                        let rest: Vec<&str> = parts.collect();
                        language.quotes.push(Quote {
                            open: open.to_owned(),
                            close: close.to_owned(),
                            escape: rest
                                .iter()
                                .find(|part| part.chars().count() == 1)
                                .and_then(|part| part.chars().next()),
                            multiline: rest.contains(&"multiline"),
                            char: rest.contains(&"char"),
                        });
                    }
                }
                "preprocessor" => language.preprocessor = parts.next().map(str::to_owned),
                "attribute" => {
                    let open = parts.next().unwrap_or_default().to_owned();
                    let close = parts.next().unwrap_or_default().to_owned();
                    language.attributes.push((open, close));
                }
                "variables" => language.variables = parts.map(str::to_owned).collect(),
                "word characters" => language.word_chars = value.replace(' ', "").chars().collect(),
                "indent after" => language.indent_after = value.chars().next(),
                "keywords" => language.add_words(parts, Style::Keyword),
                "types" => language.add_words(parts, Style::Type),
                "constants" => language.add_words(parts, Style::Constant),
                "kind" => {
                    language.kind = match value {
                        "markup" => Kind::Markup,
                        "css" => Kind::Css,
                        "keys" => Kind::Keys,
                        "ini" => Kind::Ini,
                        "markdown" => Kind::Markdown,
                        "diff" => Kind::Diff,
                        "log" => Kind::Log,
                        _ => Kind::Plain,
                    }
                }
                _ => {}
            }
        }
        if language.kind == Kind::Log {
            let errors = "error errors err fail failed failure fatal critical exception panic";
            language.add_words(errors.split(' '), Style::Error);
            language.add_words("warn warning warnings".split(' '), Style::Warning);
        }
        // `"""` has to be tried before `"`.
        language
            .quotes
            .sort_by_key(|quote| std::cmp::Reverse(quote.open.len()));
        language
    }

    fn add_words<'a>(&mut self, words: impl Iterator<Item = &'a str>, style: Style) {
        let ignore_case = self.ignore_case || self.kind == Kind::Log;
        self.words.extend(words.map(|word| {
            let word = if ignore_case {
                word.to_lowercase()
            } else {
                word.to_owned()
            };
            (word, style)
        }));
    }
}

fn entries(lines: &str) -> impl Iterator<Item = (&str, &str)> {
    lines
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (key, value) = line.split_once('=').unwrap_or((line, ""));
            (key.trim(), value.trim())
        })
}

/// A language that is read in full only when it is needed.
struct Entry {
    name: String,
    lines: String,
    language: OnceLock<Arc<Language>>,
}

impl Entry {
    fn value(&self, wanted: &str) -> &str {
        entries(&self.lines)
            .find(|(key, _)| *key == wanted)
            .map_or("", |(_, value)| value)
    }

    fn language(&self) -> Arc<Language> {
        let make = || Arc::new(Language::parse(&self.name, &self.lines));
        Arc::clone(self.language.get_or_init(make))
    }
}

pub struct Languages(Vec<Entry>);

impl Languages {
    /// `folder` has files of the user, which take precedence.
    pub fn load(folder: Option<&Path>) -> Self {
        let mut all = Vec::new();
        for file in folder
            .and_then(|folder| std::fs::read_dir(folder).ok())
            .into_iter()
            .flatten()
            .flatten()
        {
            if let Ok(text) = std::fs::read_to_string(file.path()) {
                add_entries(&text, &mut all);
            }
        }
        add_entries(include_str!("languages.txt"), &mut all);
        Self(all)
    }

    /// In alphabetical order.
    pub fn names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.0.iter().map(|entry| entry.name.as_str()).collect();
        names.sort_unstable_by_key(|name| name.to_lowercase());
        names.dedup();
        names
    }

    pub fn by_name(&self, name: &str) -> Option<Arc<Language>> {
        let entry = self
            .0
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))?;
        Some(entry.language())
    }

    pub fn detect(&self, path: Option<&Path>, first_line: &str) -> Option<Arc<Language>> {
        let name = path
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let matches = |entry: &&Entry| {
            entry.value("files").split(' ').any(|pattern| {
                let pattern = pattern.to_lowercase();
                match pattern.strip_prefix('*') {
                    Some(end) => end.len() < name.len() && name.ends_with(end),
                    None => !name.is_empty() && name == pattern,
                }
            })
        };
        if let Some(entry) = self.0.iter().find(matches) {
            return Some(entry.language());
        }
        if first_line.starts_with("<?xml") {
            return self.by_name("XML");
        }
        // `#!/usr/bin/env python3` or `#!/bin/sh -e`
        let command = first_line.strip_prefix("#!")?;
        let program = command
            .split_whitespace()
            .filter_map(|part| part.rsplit('/').next())
            .find(|part| *part != "env" && !part.starts_with('-'))?
            .trim_end_matches(|char: char| char.is_ascii_digit() || char == '.')
            .to_lowercase();
        let is_interpreter = |entry: &&Entry| {
            entry.name.to_lowercase() == program
                || entry.value("first line").split(' ').any(|n| n == program)
        };
        match program.as_str() {
            "node" | "deno" => self.by_name("JavaScript"),
            "pwsh" => self.by_name("PowerShell"),
            _ => self.0.iter().find(is_interpreter).map(Entry::language),
        }
    }
}

fn add_entries(text: &str, all: &mut Vec<Entry>) {
    for line in text.lines() {
        let heading = line
            .strip_prefix('[')
            .and_then(|rest| rest.trim_end().strip_suffix(']'));
        if let Some(name) = heading {
            all.push(Entry {
                name: name.to_owned(),
                lines: String::new(),
                language: OnceLock::new(),
            });
        } else if let Some(entry) = all.last_mut() {
            entry.lines.push_str(line);
            entry.lines.push('\n');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_get_their_language() {
        let languages = Languages::load(None);
        for (name, first_line, expected) in [
            ("main.rs", "", Some("Rust")),
            ("A.CPP", "", Some("C++")),
            ("CMakeLists.txt", "", Some("CMake")),
            ("notes.txt", "", None),
            ("Makefile", "", Some("Makefile")),
            (".gitignore", "", None),
            ("script", "#!/usr/bin/env python3", Some("Python")),
            ("script", "#!/bin/sh -e", Some("Shell")),
            ("script", "#!/usr/bin/env -S node", Some("JavaScript")),
            ("data", "<?xml version=\"1.0\"?>", Some("XML")),
            ("rs", "", None),
        ] {
            let found = languages.detect(Some(Path::new(name)), first_line);
            assert_eq!(found.map(|l| l.name.clone()).as_deref(), expected, "{name}");
        }
    }

    #[test]
    fn all_descriptions_are_complete() {
        let languages = Languages::load(None);
        assert!(30 < languages.names().len());
        for name in languages.names() {
            let language = languages.by_name(name).expect("listed");
            let has_content = language.kind != Kind::Plain
                || !language.comments.is_empty() && !language.words.is_empty()
                || !language.variables.is_empty();
            assert!(has_content, "{name}");
        }
    }

    #[test]
    fn languages_of_the_user_take_precedence() {
        let folder = std::env::temp_dir().join(format!("rwrite-languages-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("temporary folder");
        let text = "[Mine]\nfiles = *.rs *.mine\ncomment = ;\nkeywords = a b\n";
        std::fs::write(folder.join("mine.txt"), text).expect("temporary file");
        let languages = Languages::load(Some(&folder));
        std::fs::remove_dir_all(&folder).expect("own folder");
        let found = languages
            .detect(Some(Path::new("x.rs")), "")
            .expect("known");
        assert_eq!(found.name, "Mine");
        assert_eq!(found.line_comment(), Some(";"));
    }
}
