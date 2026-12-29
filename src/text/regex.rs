//! Regular expressions for searching.
//!
//! A backtracking matcher with groups, lazy repetition, lookaround and back references. It
//! counts its steps and gives up instead of running for minutes on a bad pattern.

use std::ops::Range;

/// Repetition is written out in the program, so this also limits `{1000}`.
const MAX_PROGRAM: usize = 20_000;
const MAX_NESTING: usize = 100;
/// For one call, in addition to a few steps per character. Takes about a tenth of a second.
const MAX_STEPS: usize = 20_000_000;
/// How far a lookbehind may reach, in characters.
const MAX_LOOKBEHIND: usize = 255;
const UNSET: usize = usize::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    UnclosedGroup,
    UnopenedGroup,
    UnclosedClass,
    NothingToRepeat,
    BadRepetition,
    BadEscape,
    BadRange,
    UnknownGroup,
    TooLarge,
}

/// The pattern needs too many steps for this text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooComplex;

#[derive(Clone, Debug)]
enum Node {
    Empty,
    Char(char),
    Any,
    Class(Class),
    Assert(Assertion),
    Group(Option<usize>, Box<Node>),
    BackReference(usize),
    Look {
        behind: bool,
        negative: bool,
        node: Box<Node>,
    },
    Sequence(Vec<Node>),
    Choice(Vec<Node>),
    Repeat {
        node: Box<Node>,
        min: usize,
        max: Option<usize>,
        lazy: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Assertion {
    LineStart,
    LineEnd,
    WordBoundary,
    NoWordBoundary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Digit,
    Word,
    Space,
}

#[derive(Clone, Debug, Default)]
struct Class {
    negative: bool,
    ranges: Vec<(char, char)>,
    /// `\d`, `\w` and `\s`, and whether they are negated.
    kinds: Vec<(Kind, bool)>,
}

impl Class {
    fn has(&self, char: char) -> bool {
        self.ranges
            .iter()
            .any(|(from, to)| (*from..=*to).contains(&char))
            || self.kinds.iter().any(|(kind, negative)| {
                let is = match kind {
                    Kind::Digit => char.is_ascii_digit(),
                    Kind::Word => is_word(char),
                    Kind::Space => char.is_whitespace(),
                };
                is != *negative
            })
    }

    fn matches(&self, char: char, options: Options) -> bool {
        // Otherwise `\s+` or `[^a]` would run into the next line, which surprises in an editor.
        if char == '\n' && !options.across_lines {
            return false;
        }
        let has = self.has(char)
            || (options.ignore_case && {
                let folded = fold(char);
                let upper = folded.to_uppercase().next();
                self.has(folded) || upper.is_some_and(|upper| self.has(upper))
            });
        has != self.negative
    }
}

pub fn is_word(char: char) -> bool {
    char.is_alphanumeric() || char == '_'
}

/// Characters with the same result differ only in case.
pub fn fold(char: char) -> char {
    if char.is_ascii() {
        return char.to_ascii_lowercase();
    }
    let mut lower = char.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(single), None) => single,
        _ => char,
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Options {
    ignore_case: bool,
    /// The pattern names a line break, so its matches may have several lines.
    across_lines: bool,
}

#[derive(Clone, Debug)]
enum Instruction {
    Char(char),
    Any,
    Class(usize),
    Assert(Assertion),
    BackReference(usize),
    /// Continues at the first, and at the second if that fails.
    Split(usize, usize),
    Jump(usize),
    /// Remembers the position in a slot.
    Save(usize),
    /// Fails if nothing was matched since the position in the slot.
    Progress(usize),
    /// The program of the lookaround follows. `next` is behind it.
    Look {
        behind: bool,
        negative: bool,
        next: usize,
    },
    Match,
}

/// Positions of the whole match and of the groups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Captures(Vec<Option<Range<usize>>>);

impl Captures {
    /// A match without groups.
    pub fn whole(range: Range<usize>) -> Self {
        Self(vec![Some(range)])
    }

    pub fn get(&self, group: usize) -> Option<Range<usize>> {
        self.0.get(group).cloned().flatten()
    }

    pub fn range(&self) -> Range<usize> {
        self.get(0).unwrap_or_default()
    }

    /// Moves all positions.
    pub fn shifted(mut self, by: usize) -> Self {
        for range in self.0.iter_mut().flatten() {
            *range = range.start + by..range.end + by;
        }
        self
    }
}

struct Parser<'a> {
    rest: &'a str,
    /// Including the whole match as the first.
    groups: usize,
    nesting: usize,
    highest_reference: usize,
    options: Options,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let char = self.peek()?;
        self.rest = &self.rest[char.len_utf8()..];
        Some(char)
    }

    fn eat(&mut self, text: &str) -> bool {
        match self.rest.strip_prefix(text) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn choice(&mut self) -> Result<Node, Error> {
        self.nesting += 1;
        if MAX_NESTING < self.nesting {
            return Err(Error::TooLarge);
        }
        let first = self.sequence()?;
        let node = if self.peek() == Some('|') {
            let mut options = vec![first];
            while self.eat("|") {
                options.push(self.sequence()?);
            }
            Node::Choice(options)
        } else {
            first
        };
        self.nesting -= 1;
        Ok(node)
    }

    fn sequence(&mut self) -> Result<Node, Error> {
        let mut nodes = Vec::new();
        while !matches!(self.peek(), None | Some('|' | ')')) {
            let node = self.atom()?;
            nodes.push(self.repeated(node)?);
        }
        Ok(match nodes.len() {
            0 => Node::Empty,
            _ => Node::Sequence(nodes),
        })
    }

    fn repeated(&mut self, node: Node) -> Result<Node, Error> {
        let (min, max) = if self.eat("*") {
            (0, None)
        } else if self.eat("+") {
            (1, None)
        } else if self.eat("?") {
            (0, Some(1))
        } else if let Some(counts) = self.counts()? {
            counts
        } else {
            return Ok(node);
        };
        let lazy = self.eat("?");
        if matches!(self.peek(), Some('*' | '+' | '?')) {
            return Err(Error::NothingToRepeat);
        }
        Ok(Node::Repeat {
            node: Box::new(node),
            min,
            max,
            lazy,
        })
    }

    /// `{2}`, `{2,}` or `{2,5}`. Any other brace is an ordinary character.
    fn counts(&mut self) -> Result<Option<(usize, Option<usize>)>, Error> {
        let Some((inside, behind)) = self
            .rest
            .strip_prefix('{')
            .and_then(|rest| rest.split_once('}'))
        else {
            return Ok(None);
        };
        let (min, max) = inside.split_once(',').unwrap_or((inside, inside));
        let is_number = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
        if min.is_empty() || !is_number(min) || !is_number(max) {
            return Ok(None);
        }
        let number = |text: &str| text.parse::<usize>().map_err(|_| Error::TooLarge);
        let min = number(min)?;
        let max = if max.is_empty() {
            None
        } else {
            Some(number(max)?)
        };
        if max.is_some_and(|max| max < min) {
            return Err(Error::BadRepetition);
        }
        self.rest = behind;
        Ok(Some((min, max)))
    }

    fn atom(&mut self) -> Result<Node, Error> {
        Ok(match self.next() {
            None => Node::Empty,
            Some('.') => Node::Any,
            Some('^') => Node::Assert(Assertion::LineStart),
            Some('$') => Node::Assert(Assertion::LineEnd),
            Some('*' | '+' | '?') => return Err(Error::NothingToRepeat),
            Some('[') => Node::Class(self.class()?),
            Some('(') => self.group()?,
            Some('\\') => self.escape()?,
            Some(char) => Node::Char(char),
        })
    }

    fn group(&mut self) -> Result<Node, Error> {
        // Whether it looks behind, and whether it is negated.
        let look = if self.eat("?=") {
            Some((false, false))
        } else if self.eat("?!") {
            Some((false, true))
        } else if self.eat("?<=") {
            Some((true, false))
        } else if self.eat("?<!") {
            Some((true, true))
        } else {
            None
        };
        let mut number = None;
        if look.is_none() && !self.eat("?:") {
            if self.eat("?<") || self.eat("?P<") {
                // A name makes no difference here; the group still has its number.
                let (_, rest) = self.rest.split_once('>').ok_or(Error::UnclosedGroup)?;
                self.rest = rest;
            }
            number = Some(self.groups);
            self.groups += 1;
        }
        let node = Box::new(self.choice()?);
        if !self.eat(")") {
            return Err(Error::UnclosedGroup);
        }
        Ok(match look {
            Some((behind, negative)) => Node::Look {
                behind,
                negative,
                node,
            },
            None => Node::Group(number, node),
        })
    }

    fn escape(&mut self) -> Result<Node, Error> {
        let char = self.peek().ok_or(Error::BadEscape)?;
        if let Some(kind) = kind(char) {
            self.next();
            return Ok(Node::Class(Class {
                kinds: vec![kind],
                ..Class::default()
            }));
        }
        Ok(match char {
            'b' | 'B' => {
                self.next();
                Node::Assert(if char == 'b' {
                    Assertion::WordBoundary
                } else {
                    Assertion::NoWordBoundary
                })
            }
            '1'..='9' => {
                self.next();
                let number = char as usize - '0' as usize;
                self.highest_reference = self.highest_reference.max(number);
                Node::BackReference(number)
            }
            _ => Node::Char(self.escaped_char()?),
        })
    }

    /// Behind the backslash.
    fn escaped_char(&mut self) -> Result<char, Error> {
        let char = self.next().ok_or(Error::BadEscape)?;
        Ok(match char {
            'n' => {
                self.options.across_lines = true;
                '\n'
            }
            't' => '\t',
            'r' => '\r',
            'f' => '\u{C}',
            'v' => '\u{B}',
            '0' => '\0',
            'x' | 'u' => {
                let digits = if let Some(rest) = self.rest.strip_prefix('{') {
                    let (digits, behind) = rest.split_once('}').ok_or(Error::BadEscape)?;
                    self.rest = behind;
                    digits
                } else {
                    let length = if char == 'x' { 2 } else { 4 };
                    let digits = self.rest.get(..length).ok_or(Error::BadEscape)?;
                    self.rest = &self.rest[length..];
                    digits
                };
                u32::from_str_radix(digits, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or(Error::BadEscape)?
            }
            // Letters are reserved, so that a typing error does not go unnoticed.
            _ if char.is_ascii_alphanumeric() => return Err(Error::BadEscape),
            _ => char,
        })
    }

    fn class(&mut self) -> Result<Class, Error> {
        let mut class = Class {
            negative: self.eat("^"),
            ..Class::default()
        };
        let mut first = true;
        loop {
            let char = self.next().ok_or(Error::UnclosedClass)?;
            let from = match char {
                ']' if !first => return Ok(class),
                '\\' => {
                    if let Some(kind) = self.peek().and_then(kind) {
                        self.next();
                        class.kinds.push(kind);
                        first = false;
                        continue;
                    }
                    if self.eat("b") {
                        '\u{8}'
                    } else {
                        self.escaped_char()?
                    }
                }
                _ => char,
            };
            first = false;
            let is_range = self.rest.starts_with('-') && !self.rest.starts_with("-]");
            let to = if is_range {
                self.next();
                match self.next().ok_or(Error::UnclosedClass)? {
                    '\\' => {
                        if self.peek().and_then(kind).is_some() {
                            return Err(Error::BadRange);
                        }
                        self.escaped_char()?
                    }
                    char => char,
                }
            } else {
                from
            };
            if to < from {
                return Err(Error::BadRange);
            }
            class.ranges.push((from, to));
        }
    }
}

fn kind(char: char) -> Option<(Kind, bool)> {
    let kind = match char.to_ascii_lowercase() {
        'd' => Kind::Digit,
        'w' => Kind::Word,
        's' => Kind::Space,
        _ => return None,
    };
    Some((kind, char.is_ascii_uppercase()))
}

#[derive(Clone, Debug)]
pub struct Regex {
    program: Vec<Instruction>,
    classes: Vec<Class>,
    /// Two for each group, and one for each repetition.
    slots: usize,
    groups: usize,
    options: Options,
    /// Every match starts with this character.
    first: Option<char>,
}

impl Regex {
    pub fn new(pattern: &str, ignore_case: bool) -> Result<Self, Error> {
        let mut parser = Parser {
            rest: pattern,
            groups: 1,
            nesting: 0,
            highest_reference: 0,
            options: Options {
                ignore_case,
                across_lines: pattern.contains('\n'),
            },
        };
        if parser.eat("(?i)") {
            parser.options.ignore_case = true;
        }
        let node = parser.choice()?;
        if !parser.rest.is_empty() {
            return Err(Error::UnopenedGroup);
        }
        if parser.groups <= parser.highest_reference {
            return Err(Error::UnknownGroup);
        }
        let mut regex = Self {
            program: Vec::new(),
            classes: Vec::new(),
            slots: 2 * parser.groups,
            groups: parser.groups,
            options: parser.options,
            first: None,
        };
        regex.compile(&node)?;
        regex.emit(Instruction::Match)?;
        if let Some(Instruction::Char(char)) = regex.program.first()
            && !regex.options.ignore_case
        {
            regex.first = Some(*char);
        }
        Ok(regex)
    }

    /// Whether a match can have several lines. Otherwise, lines can be searched one by one.
    pub fn across_lines(&self) -> bool {
        self.options.across_lines
    }

    fn emit(&mut self, instruction: Instruction) -> Result<usize, Error> {
        if MAX_PROGRAM <= self.program.len() {
            return Err(Error::TooLarge);
        }
        self.program.push(instruction);
        Ok(self.program.len() - 1)
    }

    fn compile(&mut self, node: &Node) -> Result<(), Error> {
        match node {
            Node::Empty => {}
            Node::Char(char) => {
                let char = if self.options.ignore_case {
                    fold(*char)
                } else {
                    *char
                };
                self.emit(Instruction::Char(char))?;
            }
            Node::Any => {
                self.emit(Instruction::Any)?;
            }
            Node::Class(class) => {
                self.classes.push(class.clone());
                self.emit(Instruction::Class(self.classes.len() - 1))?;
            }
            Node::Assert(assertion) => {
                self.emit(Instruction::Assert(*assertion))?;
            }
            Node::BackReference(group) => {
                self.emit(Instruction::BackReference(*group))?;
            }
            Node::Group(None, node) => self.compile(node)?,
            Node::Group(Some(number), node) => {
                self.emit(Instruction::Save(2 * number))?;
                self.compile(node)?;
                self.emit(Instruction::Save(2 * number + 1))?;
            }
            Node::Look {
                behind,
                negative,
                node,
            } => {
                let look = self.emit(Instruction::Match)?;
                self.compile(node)?;
                self.emit(Instruction::Match)?;
                self.program[look] = Instruction::Look {
                    behind: *behind,
                    negative: *negative,
                    next: self.program.len(),
                };
            }
            Node::Sequence(nodes) => {
                for node in nodes {
                    self.compile(node)?;
                }
            }
            Node::Choice(nodes) => {
                let mut jumps = Vec::new();
                for (index, node) in nodes.iter().enumerate() {
                    if index + 1 == nodes.len() {
                        self.compile(node)?;
                        break;
                    }
                    let split = self.emit(Instruction::Match)?;
                    self.compile(node)?;
                    jumps.push(self.emit(Instruction::Match)?);
                    self.program[split] = Instruction::Split(split + 1, self.program.len());
                }
                for jump in jumps {
                    self.program[jump] = Instruction::Jump(self.program.len());
                }
            }
            Node::Repeat {
                node,
                min,
                max,
                lazy,
            } => {
                for _ in 0..*min {
                    self.compile(node)?;
                }
                let split = |to: usize, end: usize| {
                    if *lazy {
                        Instruction::Split(end, to)
                    } else {
                        Instruction::Split(to, end)
                    }
                };
                if let Some(max) = max {
                    let mut splits = Vec::new();
                    for _ in *min..*max {
                        splits.push(self.emit(Instruction::Match)?);
                        self.compile(node)?;
                    }
                    for at in splits {
                        self.program[at] = split(at + 1, self.program.len());
                    }
                } else {
                    let start = self.emit(Instruction::Match)?;
                    let slot = self.slots;
                    self.slots += 1;
                    self.emit(Instruction::Save(slot))?;
                    self.compile(node)?;
                    self.emit(Instruction::Progress(slot))?;
                    self.emit(Instruction::Jump(start))?;
                    self.program[start] = split(start + 1, self.program.len());
                }
            }
        }
        Ok(())
    }

    /// The first match that starts at `from` or behind it. Characters before `from` count for
    /// `^`, `\b` and lookbehind.
    pub fn find(&self, text: &str, from: usize) -> Result<Option<Captures>, TooComplex> {
        let mut run = Run {
            regex: self,
            text,
            slots: vec![UNSET; self.slots],
            stack: Vec::new(),
            steps: MAX_STEPS + 16 * (text.len() - from),
        };
        let mut start = from;
        loop {
            if let Some(first) = self.first {
                match text[start..].find(first) {
                    Some(offset) => start += offset,
                    None => return Ok(None),
                }
            }
            run.slots.fill(UNSET);
            if let Some(end) = run.run(0, start)? {
                run.slots[0] = start;
                run.slots[1] = end;
                let group = |group: usize| {
                    let (from, to) = (run.slots[2 * group], run.slots[2 * group + 1]);
                    (from != UNSET && to != UNSET && from <= to).then_some(from..to)
                };
                return Ok(Some(Captures((0..self.groups).map(group).collect())));
            }
            match text[start..].chars().next() {
                Some(char) => start += char.len_utf8(),
                None => return Ok(None),
            }
        }
    }
}

enum Undo {
    /// Continue with this instruction at this position.
    Try(usize, usize),
    /// Give a slot its old value.
    Slot(usize, usize),
}

struct Run<'a> {
    regex: &'a Regex,
    text: &'a str,
    slots: Vec<usize>,
    stack: Vec<Undo>,
    steps: usize,
}

impl Run<'_> {
    fn set(&mut self, slot: usize, value: usize) {
        self.stack.push(Undo::Slot(slot, self.slots[slot]));
        self.slots[slot] = value;
    }

    /// Goes back to the last place with another way.
    fn back(&mut self, bottom: usize) -> Option<(usize, usize)> {
        while bottom < self.stack.len() {
            match self.stack.pop()? {
                Undo::Try(instruction, position) => return Some((instruction, position)),
                Undo::Slot(slot, value) => self.slots[slot] = value,
            }
        }
        None
    }

    /// Where the match ends that starts at `position`.
    fn run(&mut self, start: usize, position: usize) -> Result<Option<usize>, TooComplex> {
        let regex = self.regex;
        let options = regex.options;
        let bottom = self.stack.len();
        let (mut at, mut position) = (start, position);
        loop {
            self.steps = self.steps.checked_sub(1).ok_or(TooComplex)?;
            let next = self.text[position..].chars().next();
            let go_on = match &regex.program[at] {
                Instruction::Char(char) => next
                    .filter(|next| next == char || (options.ignore_case && fold(*next) == *char)),
                Instruction::Any => next.filter(|next| *next != '\n'),
                Instruction::Class(class) => {
                    next.filter(|next| regex.classes[*class].matches(*next, options))
                }
                other => {
                    let ok = match other {
                        Instruction::Match => {
                            // Slots keep their values, but the other ways are given up.
                            self.stack.truncate(bottom);
                            return Ok(Some(position));
                        }
                        Instruction::Assert(assertion) => self.holds(*assertion, position),
                        Instruction::BackReference(group) => {
                            let (from, to) = (self.slots[2 * group], self.slots[2 * group + 1]);
                            // A group that took no part matches nothing.
                            let wanted = if from == UNSET || to == UNSET {
                                ""
                            } else {
                                &self.text[from..to]
                            };
                            match common(wanted, &self.text[position..], options.ignore_case) {
                                Some(length) => {
                                    position += length;
                                    true
                                }
                                None => false,
                            }
                        }
                        Instruction::Split(first, second) => {
                            self.stack.push(Undo::Try(*second, position));
                            at = *first;
                            continue;
                        }
                        Instruction::Jump(to) => {
                            at = *to;
                            continue;
                        }
                        Instruction::Save(slot) => {
                            self.set(*slot, position);
                            true
                        }
                        Instruction::Progress(slot) => self.slots[*slot] != position,
                        Instruction::Look {
                            behind,
                            negative,
                            next,
                        } => {
                            let old = self.slots.clone();
                            let found = self.look(at + 1, position, *behind)?;
                            let new = std::mem::replace(&mut self.slots, old);
                            if found && !negative {
                                for (slot, value) in new.into_iter().enumerate() {
                                    if self.slots[slot] != value {
                                        self.set(slot, value);
                                    }
                                }
                            }
                            if found != *negative {
                                at = *next;
                                continue;
                            }
                            false
                        }
                        _ => false,
                    };
                    if ok {
                        at += 1;
                        continue;
                    }
                    None
                }
            };
            match go_on {
                Some(char) => {
                    position += char.len_utf8();
                    at += 1;
                }
                None => match self.back(bottom) {
                    Some(place) => (at, position) = place,
                    None => return Ok(None),
                },
            }
        }
    }

    fn look(&mut self, start: usize, position: usize, behind: bool) -> Result<bool, TooComplex> {
        if !behind {
            return Ok(self.run(start, position)?.is_some());
        }
        let text = self.text;
        let starts = text[..position]
            .char_indices()
            .rev()
            .map(|(index, _)| index);
        for from in std::iter::once(position).chain(starts.take(MAX_LOOKBEHIND)) {
            // Hide the text behind the position, so that the match cannot go beyond it.
            self.text = &text[..position];
            let end = self.run(start, from);
            self.text = text;
            if end? == Some(position) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn holds(&self, assertion: Assertion, position: usize) -> bool {
        let before = self.text[..position].chars().next_back();
        let after = self.text[position..].chars().next();
        let boundary = || before.is_some_and(is_word) != after.is_some_and(is_word);
        match assertion {
            Assertion::LineStart => before.is_none_or(|char| char == '\n'),
            Assertion::LineEnd => after.is_none_or(|char| char == '\n'),
            Assertion::WordBoundary => boundary(),
            Assertion::NoWordBoundary => !boundary(),
        }
    }
}

/// How much of `text` matches all of `wanted`.
fn common(wanted: &str, text: &str, ignore_case: bool) -> Option<usize> {
    if !ignore_case {
        return text.starts_with(wanted).then_some(wanted.len());
    }
    let mut rest = text.chars();
    for char in wanted.chars() {
        if fold(rest.next()?) != fold(char) {
            return None;
        }
    }
    Some(text.len() - rest.as_str().len())
}

/// Fills in `$1`, `\1`, `${1}`, `$0` and `$&`, and turns `\n`, `\t` and `\\` into characters.
pub fn expand<'a>(template: &str, group: impl Fn(usize) -> &'a str) -> String {
    let mut result = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(char) = chars.next() {
        let digit = |char: Option<&char>| char.and_then(|char| char.to_digit(10));
        match (char, chars.peek()) {
            ('$' | '\\', next) if digit(next).is_some() => {
                result.push_str(group(digit(next).unwrap_or(0) as usize));
                chars.next();
            }
            ('$', Some('&')) => {
                result.push_str(group(0));
                chars.next();
            }
            ('$', Some('$')) | ('\\', Some('\\')) => {
                result.push(char);
                chars.next();
            }
            ('$', Some('{')) => {
                let inside: String = chars.clone().skip(1).take_while(|c| *c != '}').collect();
                if let Ok(number) = inside.parse() {
                    result.push_str(group(number));
                    chars.nth(inside.len() + 1);
                } else {
                    result.push('$');
                }
            }
            ('\\', Some('n')) => {
                result.push('\n');
                chars.next();
            }
            ('\\', Some('t')) => {
                result.push('\t');
                chars.next();
            }
            _ => result.push(char),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matched<'a>(pattern: &str, text: &'a str) -> Option<&'a str> {
        let regex = Regex::new(pattern, false).expect(pattern);
        let captures = regex.find(text, 0).expect("not complex")?;
        Some(&text[captures.range()])
    }

    #[test]
    fn matches_like_other_engines() {
        let cases: &[(&str, &str, Option<&str>)] = &[
            ("", "abc", Some("")),
            ("b", "abc", Some("b")),
            ("x", "abc", None),
            ("a.c", "xabc", Some("abc")),
            ("a|ab|abc", "abc", Some("a")),
            ("(?:a|ab)(?:c|bcd)", "abcd", Some("abcd")),
            ("a*", "aaab", Some("aaa")),
            ("a*?b", "aaab", Some("aaab")),
            ("a+?", "aaa", Some("a")),
            ("a{2}", "aaa", Some("aa")),
            ("a{2,}", "aaaa", Some("aaaa")),
            ("a{1,2}", "aaaa", Some("aa")),
            ("a{1,2}?", "aaaa", Some("a")),
            ("a{,2}", "a{,2}", Some("a{,2}")),
            ("{", "{", Some("{")),
            ("<.+>", "<a> <b>", Some("<a> <b>")),
            ("<.+?>", "<a> <b>", Some("<a>")),
            ("[a-c]+", "xxabcab", Some("abcab")),
            ("[^a-c]+", "abxyc", Some("xy")),
            ("[]a]+", "x]a]", Some("]a]")),
            ("[a-]+", "x-a-", Some("-a-")),
            ("[\\d_]+", "ab1_2", Some("1_2")),
            ("\\w+", "  äöü_1 ", Some("äöü_1")),
            ("\\bfoo\\b", "foobar foo", Some("foo")),
            ("^b", "a\nb", Some("b")),
            ("a$", "ba\nb", Some("a")),
            ("(a*)*", "aaab", Some("aaa")),
            ("(a*)+", "b", Some("")),
            ("(?:)*x", "x", Some("x")),
            ("(\\w)\\1", "abccd", Some("cc")),
            ("foo(?=bar)", "foobaz foobar", Some("foo")),
            ("foo(?!bar)", "foobar foobaz", Some("foo")),
            ("(?<=\\$)\\d+", "12 $34", Some("34")),
            ("(?<!\\$)\\b\\d+", "$12 34", Some("34")),
            ("(?<name>a)(b)", "ab", Some("ab")),
            ("\\x41\\u0042\\x{1F600}", "AB😀", Some("AB😀")),
            ("\\.\\*\\[", ".*[", Some(".*[")),
            ("a.b", "a\nb", None),
            ("[^x]+", "ab\ncd", Some("ab")),
            ("\\s+", "a \n b", Some(" ")),
            ("a\\s*\\nb", "a \nb", Some("a \nb")),
        ];
        for (pattern, text, expected) in cases {
            assert_eq!(matched(pattern, text), *expected, "/{pattern}/ in {text:?}");
        }
    }

    #[test]
    fn case_can_be_ignored() {
        let regex = |pattern| Regex::new(pattern, true).expect(pattern);
        for (pattern, text) in [("STRASSE", "straSSe"), ("[ä-ö]", "Ö"), ("[A-C]x", "bX")] {
            assert!(
                regex(pattern).find(text, 0).expect("simple").is_some(),
                "{pattern}"
            );
        }
        assert!(
            Regex::new("(?i)abc", false)
                .expect("valid")
                .options
                .ignore_case
        );
    }

    #[test]
    fn groups_have_positions() {
        let regex = Regex::new("(\\d+)-(\\d+)|(x)", false).expect("valid");
        let captures = regex.find("a 12-345", 0).expect("simple").expect("a match");
        assert_eq!(captures.get(1), Some(2..4));
        assert_eq!(captures.get(2), Some(5..8));
        assert_eq!(captures.get(3), None);
        // A group inside of a way that failed must not stay set.
        let regex = Regex::new("(?:(a)b|ac)", false).expect("valid");
        let captures = regex.find("ac", 0).expect("simple").expect("a match");
        assert_eq!(captures.get(1), None);
    }

    #[test]
    fn wrong_patterns_are_errors() {
        for (pattern, error) in [
            ("(a", Error::UnclosedGroup),
            ("a)", Error::UnopenedGroup),
            ("[a", Error::UnclosedClass),
            ("*a", Error::NothingToRepeat),
            ("a**", Error::NothingToRepeat),
            ("a{3,2}", Error::BadRepetition),
            ("\\", Error::BadEscape),
            ("\\q", Error::BadEscape),
            ("[z-a]", Error::BadRange),
            ("(a)\\2", Error::UnknownGroup),
            ("(?:a{1000}){1000}", Error::TooLarge),
        ] {
            assert_eq!(Regex::new(pattern, false).err(), Some(error), "{pattern}");
        }
        assert_eq!(
            Regex::new(&"(".repeat(100_000), false).err(),
            Some(Error::TooLarge)
        );
    }

    #[test]
    fn an_expensive_pattern_ends() {
        let regex = Regex::new("(a|a)*b", false).expect("valid");
        assert_eq!(regex.find(&"a".repeat(60), 0), Err(TooComplex));
    }

    #[test]
    fn replacements_are_filled_in() {
        let groups = ["all", "one", "two"];
        let expand = |template| expand(template, |n| groups.get(n).copied().unwrap_or(""));
        assert_eq!(expand("$1-\\2 $0 $& ${2}x"), "one-two all all twox");
        assert_eq!(expand("$$1 \\\\1 $x \\n\\t$9 ${a}"), "$1 \\1 $x \n\t ${a}");
    }
}
