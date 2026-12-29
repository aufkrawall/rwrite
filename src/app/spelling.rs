//! Checks the spelling with what the system offers. Nothing is loaded before it is wanted.

use std::{collections::HashMap, ops::Range};

use super::App;
use crate::platform::SpellChecker;

#[derive(Default)]
pub struct Spelling {
    started: bool,
    checkers: Vec<SpellChecker>,
    /// What is wrong in a line. Checking takes much longer than looking it up.
    lines: HashMap<String, Vec<Range<usize>>>,
}

impl Spelling {
    /// `languages` is empty for those of the system.
    pub fn start(&mut self, languages: &[String]) {
        if self.started {
            return;
        }
        self.started = true;
        self.checkers = SpellChecker::start(languages);
    }

    pub fn wrong_words(&mut self, line: &str) -> Vec<Range<usize>> {
        const LONGEST: usize = 5000;
        if self.checkers.is_empty() || line.trim().is_empty() || LONGEST < line.len() {
            return Vec::new();
        }
        if let Some(known) = self.lines.get(line) {
            return known.clone();
        }
        let wrong = self.check(line);
        if 2000 < self.lines.len() {
            self.lines.clear();
        }
        self.lines.insert(line.to_owned(), wrong.clone());
        wrong
    }

    /// A word is wrong if no language knows it.
    fn check(&self, line: &str) -> Vec<Range<usize>> {
        let (first, others) = self.checkers.split_first().expect("checked above");
        let mut wrong = first.check(line);
        wrong.retain(|range| {
            let word = line.get(range.clone()).unwrap_or("");
            is_plain_word(line, range)
                && others.iter().all(|checker| !checker.check(word).is_empty())
        });
        wrong
    }

    pub fn suggestions(&self, word: &str) -> Vec<String> {
        let mut result: Vec<String> = Vec::new();
        for checker in &self.checkers {
            for word in checker.suggestions(word).into_iter().take(5) {
                if !result.contains(&word) {
                    result.push(word);
                }
            }
        }
        result
    }

    pub fn add(&mut self, word: &str) {
        for checker in &self.checkers {
            checker.add(word);
        }
        self.lines.clear();
    }
}

/// Not a name from a program, an address or a number.
fn is_plain_word(line: &str, range: &Range<usize>) -> bool {
    let Some(word) = line.get(range.clone()) else {
        return false;
    };
    let is_name = word.contains(|c: char| c.is_ascii_digit() || c == '_')
        || word.chars().skip(1).any(char::is_uppercase);
    let before = line[..range.start].chars().next_back();
    let after = line[range.end..].chars().next();
    let touches = |c: Option<char>| c.is_some_and(|c| "_@/\\#$%&=<>~".contains(c));
    let start = line[..range.start]
        .rfind(char::is_whitespace)
        .map_or(0, |i| i + 1);
    let is_address = line[start..range.start].contains("://");
    !is_name && !touches(before) && !touches(after) && !is_address
}

impl App {
    /// The word at the cursor, if it is marked as wrong.
    pub(super) fn misspelled_word(&mut self) -> Option<String> {
        let editor = &self.tabs[self.active].editor;
        let buffer = editor.buffer();
        let head = editor.primary().head;
        let line = buffer.line_at(head);
        let start = buffer.line_start(line);
        let content = buffer.line(line).into_owned();
        let position = head - start;
        let wrong = self.spelling.wrong_words(&content);
        let range = wrong
            .into_iter()
            .find(|range| range.start <= position && position <= range.end)?;
        Some(content[range].to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_programs_are_left_alone() {
        let line = "wrng some_name camelCase x86 https://exmple.org/pth a@bcd Wrng";
        let expected = [true, false, false, false, false, false, true];
        let words = ["wrng", "name", "camelCase", "x86", "exmple", "bcd", "Wrng"];
        for (word, expected) in words.into_iter().zip(expected) {
            let start = line.find(word).expect("part of the line");
            let range = start..start + word.len();
            assert_eq!(is_plain_word(line, &range), expected, "{word}");
        }
    }
}
