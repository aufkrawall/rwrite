//! Reads `.editorconfig` files, see <https://editorconfig.org>.

use std::{collections::HashMap, fs, path::Path};

use crate::text::{
    encoding::{CodePage, Encoding, LineEnding},
    regex::Regex,
};

/// What the files say about one file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub indent_with_tabs: Option<bool>,
    pub indent_width: Option<usize>,
    pub tab_width: Option<usize>,
    pub line_ending: Option<LineEnding>,
    pub encoding: Option<Encoding>,
    pub trim_trailing: Option<bool>,
    pub final_line_break: Option<bool>,
}

impl Rules {
    pub fn for_file(path: &Path) -> Self {
        let mut texts = Vec::new();
        for folder in path.ancestors().skip(1) {
            let Ok(text) = fs::read_to_string(folder.join(".editorconfig")) else {
                continue;
            };
            let is_root = is_root(&text);
            texts.push((folder.to_owned(), text));
            if is_root {
                break;
            }
        }
        let mut values = HashMap::new();
        for (folder, text) in texts.iter().rev() {
            if let Ok(relative) = path.strip_prefix(folder) {
                let relative = relative.to_string_lossy().replace('\\', "/");
                collect(text, &relative, &mut values);
            }
        }
        Self::from_values(&values)
    }

    fn from_values(values: &HashMap<String, String>) -> Self {
        let get = |name: &str| {
            let value = values.get(name).map(String::as_str);
            value.filter(|value| *value != "unset")
        };
        let number = |name| {
            get(name)
                .and_then(|value| value.parse().ok())
                .filter(|number| (1..=16).contains(number))
        };
        let truth = |name| match get(name) {
            Some("true") => Some(true),
            Some("false") => Some(false),
            _ => None,
        };
        let tab_width = number("tab_width");
        let indent_with_tabs = match get("indent_style") {
            Some("tab") => Some(true),
            Some("space") => Some(false),
            _ => None,
        };
        let indent_width = match get("indent_size") {
            Some("tab") => tab_width,
            None if indent_with_tabs == Some(true) => tab_width,
            _ => number("indent_size"),
        };
        Self {
            indent_with_tabs,
            indent_width,
            tab_width: tab_width.or(indent_width.filter(|_| indent_with_tabs == Some(true))),
            line_ending: match get("end_of_line") {
                Some("lf") => Some(LineEnding::Lf),
                Some("crlf") => Some(LineEnding::CrLf),
                Some("cr") => Some(LineEnding::Cr),
                _ => None,
            },
            encoding: match get("charset") {
                Some("utf-8") => Some(Encoding::Utf8),
                Some("utf-8-bom") => Some(Encoding::Utf8Bom),
                Some("utf-16le") => Some(Encoding::Utf16Le),
                Some("utf-16be") => Some(Encoding::Utf16Be),
                Some("latin1") => Some(Encoding::Single(CodePage::Iso8859_1)),
                _ => None,
            },
            trim_trailing: truth("trim_trailing_whitespace"),
            final_line_break: truth("insert_final_newline"),
        }
    }
}

enum Line<'a> {
    Section(&'a str),
    Pair(String, String),
}

fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    text.trim_start_matches('\u{FEFF}')
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with(['#', ';']))
        .filter_map(|line| {
            if let Some(section) = line.strip_prefix('[') {
                return section.strip_suffix(']').map(Line::Section);
            }
            let (name, value) = line.split_once('=')?;
            let (name, value) = (name.trim().to_lowercase(), value.trim().to_lowercase());
            Some(Line::Pair(name, value))
        })
}

fn is_root(text: &str) -> bool {
    lines(text)
        .take_while(|line| matches!(line, Line::Pair(..)))
        .any(|line| matches!(line, Line::Pair(name, value) if name == "root" && value == "true"))
}

fn collect(text: &str, relative: &str, values: &mut HashMap<String, String>) {
    let mut applies = false;
    for line in lines(text) {
        match line {
            Line::Section(pattern) => applies = matches(pattern, relative),
            Line::Pair(name, value) if applies => {
                values.insert(name, value);
            }
            Line::Pair(..) => {}
        }
    }
}

fn matches(pattern: &str, relative: &str) -> bool {
    // Without a slash, a pattern is about names in all folders.
    let mut regex = String::from("^");
    if !pattern.contains('/') {
        regex.push_str("(?:.*/)?");
    }
    let pattern = pattern.strip_prefix('/').unwrap_or(pattern);
    regex.push_str(&to_regex(pattern));
    regex.push('$');
    let Ok(regex) = Regex::new(&regex, false) else {
        return false;
    };
    matches!(regex.find(relative, 0), Ok(Some(_)))
}

fn to_regex(pattern: &str) -> String {
    let mut result = String::new();
    let mut chars = pattern.chars().peekable();
    let is_balanced = pattern.matches('{').count() == pattern.matches('}').count();
    let mut depth = 0usize;
    while let Some(char) = chars.next() {
        match char {
            '*' if chars.next_if_eq(&'*').is_some() => result.push_str(".*"),
            '*' => result.push_str("[^/]*"),
            '?' => result.push_str("[^/]"),
            '[' if chars.clone().any(|c| c == ']') => {
                result.push('[');
                if chars.next_if_eq(&'!').is_some() {
                    result.push('^');
                }
                for char in chars.by_ref() {
                    if char == ']' {
                        break;
                    }
                    if matches!(char, '\\' | '[' | '^') {
                        result.push('\\');
                    }
                    result.push(char);
                }
                result.push(']');
            }
            '{' if is_balanced => {
                let inside: String = chars.clone().take_while(|c| *c != '}').collect();
                if let Some((from, to)) = inside.split_once("..")
                    && let (Ok(from), Ok(to)) = (from.parse::<i32>(), to.parse::<i32>())
                    && to.saturating_sub(from) < 1000
                {
                    let numbers: Vec<String> = (from..=to).map(|n| n.to_string()).collect();
                    result.push_str(&format!("(?:{})", numbers.join("|")));
                    chars.by_ref().find(|c| *c == '}');
                } else if inside.contains(',') || inside.contains('{') {
                    depth += 1;
                    result.push_str("(?:");
                } else {
                    result.push_str(&format!("\\{{{}\\}}", to_regex(&inside)));
                    chars.by_ref().find(|c| *c == '}');
                }
            }
            '}' if 0 < depth => {
                depth -= 1;
                result.push(')');
            }
            ',' if 0 < depth => result.push('|'),
            '\\' => {
                if let Some(next) = chars.next() {
                    push_literal(&mut result, next);
                }
            }
            char => push_literal(&mut result, char),
        }
    }
    result
}

fn push_literal(regex: &mut String, char: char) {
    if char.is_ascii_punctuation() {
        regex.push('\\');
    }
    regex.push(char);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        for (pattern, path, expected) in [
            ("*", "a/b.txt", true),
            ("*.rs", "src/main.rs", true),
            ("*.rs", "main.rss", false),
            ("/*.rs", "src/main.rs", false),
            ("src/**.rs", "src/a/b.rs", true),
            ("src/*.rs", "src/a/b.rs", false),
            ("*.{js,ts}", "a.ts", true),
            ("*.{js}", "a.js", false),
            ("*.{js}", "a.{js}", true),
            ("file{1..3}.txt", "file2.txt", true),
            ("file{1..3}.txt", "file4.txt", false),
            ("[Mm]akefile", "x/Makefile", true),
            ("[!a].c", "a.c", false),
            ("[!a].c", "b.c", true),
            ("{a,b/c}.h", "b/c.h", true),
        ] {
            assert_eq!(matches(pattern, path), expected, "{pattern} {path}");
        }
    }

    #[test]
    fn closer_files_and_later_sections_win() {
        let folder = std::env::temp_dir().join(format!("rwrite-config-{}", std::process::id()));
        let inner = folder.join("inner");
        fs::create_dir_all(&inner).expect("temporary folder");
        let outer_text = "root = true\n[*]\nindent_style = space\nindent_size = 2\n\
                          charset = latin1\n[*.md]\ntrim_trailing_whitespace = false\n";
        fs::write(folder.join(".editorconfig"), outer_text).expect("written");
        let inner_text = "# comment\n[*]\nindent_style=tab\nTAB_WIDTH = 8\nindent_size = tab\n\
                          end_of_line = lf\ncharset = unset";
        fs::write(inner.join(".editorconfig"), inner_text).expect("written");
        let outer = Rules::for_file(&folder.join("a.md"));
        assert_eq!(outer.indent_width, Some(2));
        assert_eq!(outer.trim_trailing, Some(false));
        assert_eq!(outer.encoding, Some(Encoding::Single(CodePage::Iso8859_1)));
        let rules = Rules::for_file(&inner.join("a.md"));
        let expected = Rules {
            indent_with_tabs: Some(true),
            indent_width: Some(8),
            tab_width: Some(8),
            line_ending: Some(LineEnding::Lf),
            trim_trailing: Some(false),
            ..Rules::default()
        };
        assert_eq!(rules, expected);
        let _ = fs::remove_dir_all(&folder);
    }
}
