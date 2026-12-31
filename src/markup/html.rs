//! Reads HTML: whole pages, and the pieces that browsers put on the clipboard.
//!
//! Only what the text means is kept, not how the page looks. Scripts, forms and styles are left
//! out, and nothing is loaded.

use super::{
    Align, Block, DEEPEST, Item, Line, SpanStyle, decode_entities, plain, push, safe_address, trim,
};

pub fn read(text: &str) -> Vec<Block> {
    let page = Page::parse(text);
    let mut writer = Writer::new(&page);
    writer.children(0, &SpanStyle::default(), 0);
    writer.finish()
}

enum Node<'a> {
    Text(String),
    Element {
        name: String,
        attributes: &'a str,
        children: Vec<usize>,
    },
}

/// All nodes in one list, and the number of what is around each. The first one contains
/// everything.
struct Page<'a> {
    nodes: Vec<Node<'a>>,
    parents: Vec<usize>,
}

/// They have no content and no end.
const EMPTY: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];
/// Their content is not HTML.
const RAW: &[&str] = &["script", "style", "textarea", "title"];
const IGNORED: &[&str] = &[
    "audio", "button", "canvas", "head", "iframe", "noscript", "object", "script", "select",
    "style", "svg", "template", "textarea", "title", "video",
];
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "caption",
    "center",
    "dd",
    "details",
    "dialog",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "html",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
];

/// Whether `name` is an element that ends an open `<p>`, or stands beside text as a block.
pub fn is_block(name: &str) -> bool {
    BLOCKS.contains(&name)
}

/// Which open elements a new one ends, and which ones keep it from looking further up.
fn implied_ends(name: &str) -> (&'static [&'static str], &'static [&'static str]) {
    match name {
        "li" => (&["li"], &["ul", "ol"]),
        "dt" | "dd" => (&["dt", "dd"], &["dl"]),
        "tr" => (&["tr"], &["table"]),
        "td" | "th" => (&["td", "th"], &["tr", "table"]),
        "tbody" | "thead" | "tfoot" => (&["tbody", "thead", "tfoot"], &["table"]),
        _ if is_block(name) => (&["p"], &["td", "th", "li", "table", "div", "blockquote"]),
        _ => (&[], &[]),
    }
}

/// A tag at the start of a text that begins with `<`.
pub struct Tag<'a> {
    pub name: String,
    pub closing: bool,
    pub attributes: &'a str,
    pub length: usize,
}

impl<'a> Tag<'a> {
    pub fn read(text: &'a str) -> Option<Self> {
        let bytes = text.as_bytes();
        let closing = bytes.get(1) == Some(&b'/');
        let start = if closing { 2 } else { 1 };
        if !bytes.get(start)?.is_ascii_alphabetic() {
            return None;
        }
        let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b':');
        let end = start
            + bytes[start..]
                .iter()
                .take_while(|byte| is_name(byte))
                .count();
        // A `>` within quotes does not end the tag. Quotes count only behind a `=`.
        let mut quote = None;
        let mut before = b' ';
        for (index, byte) in bytes.iter().enumerate().skip(end) {
            match (quote, byte) {
                (Some(open), byte) if open == *byte => quote = None,
                (Some(_), _) => {}
                (None, b'"' | b'\'') if before == b'=' => quote = Some(*byte),
                (None, b'>') => {
                    return Some(Self {
                        name: text[start..end].to_ascii_lowercase(),
                        closing,
                        attributes: &text[end..index],
                        length: index + 1,
                    });
                }
                _ => {}
            }
            if !byte.is_ascii_whitespace() {
                before = *byte;
            }
        }
        None
    }
}

/// The value of an attribute, empty if it has none.
pub fn attribute(attributes: &str, name: &str) -> Option<String> {
    let mut rest = attributes;
    loop {
        rest = rest.trim_start_matches(|char: char| char.is_ascii_whitespace() || char == '/');
        if rest.is_empty() {
            return None;
        }
        let is_end = |char: char| char.is_ascii_whitespace() || matches!(char, '=' | '/');
        // At least one character, so that every round gets further.
        let first = rest.chars().next().map_or(1, char::len_utf8);
        let end = rest[first..]
            .find(is_end)
            .map_or(rest.len(), |end| end + first);
        let found = rest[..end].eq_ignore_ascii_case(name);
        rest = rest[end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let quote = after
                .chars()
                .next()
                .filter(|char| matches!(char, '"' | '\''));
            if let Some(quote) = quote {
                let inside = &after[1..];
                let end = inside.find(quote).unwrap_or(inside.len());
                value = &inside[..end];
                rest = inside.get(end + 1..).unwrap_or_default();
            } else {
                let end = after.find(|char: char| char.is_ascii_whitespace());
                let end = end.unwrap_or(after.len());
                value = &after[..end];
                rest = &after[end..];
            }
        }
        if found {
            return Some(decode_entities(value));
        }
    }
}

/// Where a comment or something else that starts with `<!` or `<?` ends.
pub fn declaration_end(text: &str) -> Option<usize> {
    if let Some(comment) = text.strip_prefix("<!--") {
        // `<!-->` is an empty one.
        if comment.starts_with('>') {
            return Some(5);
        }
        return Some(comment.find("-->").map_or(text.len(), |end| end + 7));
    }
    if text.starts_with("<!") || text.starts_with("<?") {
        return Some(text.find('>').map_or(text.len(), |end| end + 1));
    }
    None
}

/// Where the next `</name` is, whatever its case.
fn raw_end(text: &str, name: &str) -> usize {
    let mut from = 0;
    while let Some(start) = text[from..].find("</") {
        let start = from + start;
        let found = text.get(start + 2..start + 2 + name.len());
        if found.is_some_and(|found| found.eq_ignore_ascii_case(name)) {
            return start;
        }
        from = start + 2;
    }
    text.len()
}

impl<'a> Page<'a> {
    fn parse(text: &'a str) -> Self {
        let mut page = Self {
            nodes: vec![Node::Element {
                name: String::new(),
                attributes: "",
                children: Vec::new(),
            }],
            parents: vec![0],
        };
        // The open elements, with the number of the node and the name.
        let mut open: Vec<(usize, String)> = vec![(0, String::new())];
        let mut rest = text;
        // Once no tag ends any more, none has to be looked for again.
        let last_end = text.rfind('>').map_or(0, |end| end + 1);
        while !rest.is_empty() {
            let end = rest.find('<').unwrap_or(rest.len());
            if end != 0 {
                page.add(&open, Node::Text(decode_entities(&rest[..end])));
                rest = &rest[end..];
                continue;
            }
            if let Some(end) = declaration_end(rest) {
                rest = &rest[end..];
                continue;
            }
            let is_possible = text.len() - rest.len() < last_end;
            let Some(tag) = is_possible.then(|| Tag::read(rest)).flatten() else {
                page.add(&open, Node::Text("<".to_owned()));
                rest = &rest[1..];
                continue;
            };
            rest = &rest[tag.length..];
            if tag.closing {
                // Cells do not end what is around their table.
                let stop = if tag.name == "table" { "" } else { "table" };
                let place = open
                    .iter()
                    .rposition(|(_, name)| *name == tag.name || !stop.is_empty() && name == stop);
                if let Some(place) = place.filter(|place| open[*place].1 == tag.name) {
                    open.truncate(place.max(1));
                }
                continue;
            }
            let (ends, stops) = implied_ends(&tag.name);
            let place = open.iter().rposition(|(_, name)| {
                ends.contains(&name.as_str()) || stops.contains(&name.as_str())
            });
            if let Some(place) = place.filter(|place| ends.contains(&open[*place].1.as_str())) {
                open.truncate(place);
            }
            let node = page.add(
                &open,
                Node::Element {
                    name: tag.name.clone(),
                    attributes: tag.attributes,
                    children: Vec::new(),
                },
            );
            if EMPTY.contains(&tag.name.as_str()) {
                continue;
            }
            if RAW.contains(&tag.name.as_str()) {
                rest = &rest[raw_end(rest, &tag.name)..];
            }
            // Pages have many elements around each other, but no useful one has that many.
            if open.len() < 400 {
                open.push((node, tag.name));
            }
        }
        page
    }

    fn add(&mut self, open: &[(usize, String)], node: Node<'a>) -> usize {
        let number = self.nodes.len();
        let parent = open.last().map_or(0, |(parent, _)| *parent);
        self.nodes.push(node);
        self.parents.push(parent);
        if let Node::Element { children, .. } = &mut self.nodes[parent] {
            children.push(number);
        }
        number
    }

    fn children(&self, node: usize) -> &[usize] {
        match &self.nodes[node] {
            Node::Element { children, .. } => children,
            Node::Text(_) => &[],
        }
    }

    fn name(&self, node: usize) -> &str {
        match &self.nodes[node] {
            Node::Element { name, .. } => name,
            Node::Text(_) => "",
        }
    }

    fn attribute(&self, node: usize, name: &str) -> Option<String> {
        match &self.nodes[node] {
            Node::Element { attributes, .. } => attribute(attributes, name),
            Node::Text(_) => None,
        }
    }

    /// A node below `node` for which `wanted` is true. Does not call itself, because the page may
    /// be deep.
    fn find(&self, node: usize, wanted: impl Fn(usize) -> bool) -> Option<usize> {
        let mut waiting: Vec<usize> = self.children(node).iter().rev().copied().collect();
        while let Some(node) = waiting.pop() {
            if wanted(node) {
                return Some(node);
            }
            waiting.extend(self.children(node).iter().rev());
        }
        None
    }

    /// All text as it is, with line breaks for `<br>` and between lines that are blocks.
    fn raw_text(&self, node: usize) -> String {
        let mut result = String::new();
        let mut waiting = vec![node];
        while let Some(node) = waiting.pop() {
            match &self.nodes[node] {
                Node::Text(text) => result.push_str(text),
                Node::Element { name, children, .. } => {
                    if IGNORED.contains(&name.as_str()) {
                        continue;
                    }
                    let is_line = is_block(name) && name != "pre";
                    if name == "br" || is_line && !result.is_empty() && !result.ends_with('\n') {
                        result.push('\n');
                    }
                    waiting.extend(children.iter().rev());
                }
            }
        }
        result.replace("\r\n", "\n").replace('\u{A0}', " ")
    }

    /// The item of a list that contains `node` most closely.
    fn item_around(&self, node: usize) -> usize {
        let mut node = self.parents[node];
        while node != 0 && self.name(node) != "li" {
            node = self.parents[node];
        }
        node
    }

    fn is_hidden(&self, node: usize) -> bool {
        let style = self.attribute(node, "style").unwrap_or_default();
        self.attribute(node, "hidden").is_some()
            || declaration(&style, "display") == Some("none")
            || declaration(&style, "visibility") == Some("hidden")
    }
}

/// The value of a property in a `style` attribute.
fn declaration<'a>(style: &'a str, property: &str) -> Option<&'a str> {
    style.split(';').rev().find_map(|part| {
        let (name, value) = part.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case(property)
            .then(|| value.trim())
    })
}

/// Turns nodes into blocks. Text that is not in a block of its own becomes a paragraph.
struct Writer<'a> {
    page: &'a Page<'a>,
    blocks: Vec<Block>,
    line: Line,
}

impl<'a> Writer<'a> {
    fn new(page: &'a Page<'a>) -> Self {
        Self {
            page,
            blocks: Vec::new(),
            line: Line::new(),
        }
    }

    fn finish(mut self) -> Vec<Block> {
        self.end_line();
        self.blocks
    }

    fn end_line(&mut self) {
        let mut line = std::mem::take(&mut self.line);
        trim(&mut line);
        if !line.is_empty() {
            self.blocks.push(Block::Paragraph(line));
        }
    }

    /// What is below `node`, as blocks of its own.
    fn inside(&self, node: usize, style: &SpanStyle, depth: usize) -> Vec<Block> {
        let mut writer = Self::new(self.page);
        writer.children(node, style, depth);
        writer.finish()
    }

    /// The same as one line, for headings and cells.
    fn inside_line(&self, node: usize, style: &SpanStyle, depth: usize) -> Line {
        let mut line = Line::new();
        for block in self.inside(node, style, depth) {
            if !line.is_empty() {
                push(&mut line, "\n", &SpanStyle::default());
            }
            join(&mut line, block);
        }
        line
    }

    fn children(&mut self, node: usize, style: &SpanStyle, depth: usize) {
        for child in self.page.children(node) {
            self.node(*child, style, depth + 1);
        }
    }

    fn text(&mut self, text: &str, style: &SpanStyle) {
        // White space between two words counts once, whatever elements it is in.
        let mut result = String::with_capacity(text.len());
        let last = self.line.last().and_then(|span| span.text.chars().last());
        let mut after_space = last.is_none_or(|char| char == ' ' || char == '\n');
        for char in text.chars() {
            if matches!(char, ' ' | '\n' | '\t' | '\r' | '\x0C') {
                if !after_space {
                    result.push(' ');
                }
                after_space = true;
            } else if !matches!(char, '\u{200B}' | '\u{FEFF}' | '\u{AD}') {
                result.push(if char == '\u{A0}' { ' ' } else { char });
                after_space = false;
            }
        }
        push(&mut self.line, &result, style);
    }

    fn node(&mut self, node: usize, style: &SpanStyle, depth: usize) {
        let page = self.page;
        let (name, attributes) = match &page.nodes[node] {
            Node::Text(text) => return self.text(text, style),
            Node::Element {
                name, attributes, ..
            } => (name.as_str(), *attributes),
        };
        if IGNORED.contains(&name) || page.is_hidden(node) {
            return;
        }
        // Real pages reach a depth of about 100, but most of that is `<div>`, which costs little.
        if 4 * DEEPEST < depth {
            let text = page.raw_text(node);
            return self.text(&text, style);
        }
        match name {
            "br" => {
                while let Some(last) = self.line.last_mut().filter(|s| s.text.ends_with(' ')) {
                    last.text.pop();
                }
                push(&mut self.line, "\n", &SpanStyle::default());
            }
            "hr" => {
                self.end_line();
                self.blocks.push(Block::Rule);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.end_line();
                let mut line = self.inside_line(node, &SpanStyle::default(), depth);
                for span in &mut line {
                    span.text = span.text.replace('\n', " ");
                    span.style.bold = false;
                }
                if !line.is_empty() {
                    let level = name.as_bytes()[1] - b'0';
                    self.blocks.push(Block::Heading(level, line));
                }
            }
            "pre" => self.code(node),
            "blockquote" => {
                self.end_line();
                let blocks = self.inside(node, style, depth);
                if !blocks.is_empty() {
                    self.blocks.push(Block::Quote(blocks));
                }
            }
            "ul" | "ol" | "menu" => {
                self.end_line();
                self.list(node, name == "ol", style, depth);
            }
            "table" => {
                self.end_line();
                self.table(node, style, depth);
            }
            "img" => self.image(attributes, style),
            "math" => self.formula(node, style),
            _ if is_formula(attributes) => self.formula(node, style),
            _ if is_code(attributes) => self.code(node),
            _ => {
                let style = inline_style(name, attributes, style);
                if is_block(name) {
                    self.end_line();
                    self.children(node, &style, depth);
                    self.end_line();
                } else if matches!(name, "code" | "kbd" | "samp" | "tt") {
                    let text = page.raw_text(node).replace('\n', " ");
                    push(&mut self.line, &text, &style);
                } else {
                    self.children(node, &style, depth);
                }
            }
        }
    }

    /// Websites often put a bar with the language and a button into the `<pre>`, beside the
    /// `<code>`.
    fn code(&mut self, node: usize) {
        self.end_line();
        let page = self.page;
        let code = page.find(node, |node| page.name(node) == "code");
        let source = code.unwrap_or(node);
        let language = [source, node, page.parents[node]]
            .into_iter()
            .find_map(|node| language(&page.attribute(node, "class")?))
            .unwrap_or_default();
        let text = page.raw_text(source);
        let text = text.strip_prefix('\n').unwrap_or(&text).trim_end();
        if !text.is_empty() {
            self.blocks.push(Block::Code {
                language,
                text: text.to_owned(),
            });
        }
    }

    fn list(&mut self, node: usize, is_numbered: bool, style: &SpanStyle, depth: usize) {
        let page = self.page;
        let mut items: Vec<Item> = Vec::new();
        for child in page.children(node).iter().copied() {
            let name = page.name(child);
            if name == "li" {
                let checkbox = page.find(child, |node| {
                    page.name(node) == "input"
                        && page.item_around(node) == child
                        && page
                            .attribute(node, "type")
                            .is_some_and(|kind| kind.eq_ignore_ascii_case("checkbox"))
                });
                items.push(Item {
                    done: checkbox.map(|node| page.attribute(node, "checked").is_some()),
                    blocks: self.inside(child, style, depth),
                });
            } else if !name.is_empty() {
                // A list right in a list belongs to the item before it.
                let mut writer = Self::new(page);
                writer.node(child, style, depth + 1);
                let blocks = writer.finish();
                match items.last_mut() {
                    Some(last) => last.blocks.extend(blocks),
                    None => self.blocks.extend(blocks),
                }
            }
        }
        items.retain(|item| !item.blocks.is_empty());
        if !items.is_empty() {
            let start = page.attribute(node, "start").and_then(|s| s.parse().ok());
            self.blocks.push(Block::List {
                start: is_numbered.then(|| start.unwrap_or(1)),
                items,
            });
        }
    }

    fn table(&mut self, node: usize, style: &SpanStyle, depth: usize) {
        let page = self.page;
        let mut rows = Vec::new();
        for part in page.children(node) {
            match page.name(*part) {
                "tr" => rows.push(*part),
                "caption" => {
                    self.children(*part, style, depth);
                    self.end_line();
                }
                "thead" | "tbody" | "tfoot" => {
                    let inside = page.children(*part).iter().copied();
                    rows.extend(inside.filter(|row| page.name(*row) == "tr"));
                }
                _ => {}
            }
        }
        let is_cell = |node: &usize| matches!(page.name(*node), "td" | "th");
        let cells: Vec<Vec<(usize, Vec<Block>)>> = rows
            .iter()
            .map(|row| {
                let cells = page.children(*row).iter().copied().filter(is_cell);
                cells
                    .map(|cell| (cell, self.inside(cell, style, depth)))
                    .collect()
            })
            .collect();
        // Old pages and mails use tables to arrange things, and forums for posts.
        let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
        let is_simple = |block: &Block| matches!(block, Block::Paragraph(_) | Block::Heading(..));
        let mut contents = cells.iter().flatten();
        if columns < 2 || !contents.all(|(_, blocks)| blocks.iter().all(is_simple)) {
            let contents = cells.into_iter().flatten();
            self.blocks.extend(contents.flat_map(|(_, blocks)| blocks));
            return;
        }
        let mut align = vec![Align::Left; columns];
        for (column, align) in align.iter_mut().enumerate() {
            let cells = cells.iter().filter_map(|row| row.get(column));
            let found = cells.into_iter().find_map(|(node, _)| {
                let style = page.attribute(*node, "style").unwrap_or_default();
                let value = declaration(&style, "text-align")
                    .map(str::to_owned)
                    .or_else(|| page.attribute(*node, "align"));
                match value.as_deref() {
                    Some("right" | "end") => Some(Align::Right),
                    Some("center") => Some(Align::Center),
                    _ => None,
                }
            });
            *align = found.unwrap_or_default();
        }
        let rows = cells.into_iter().filter(|row| !row.is_empty());
        let rows = rows.map(|row| {
            let mut lines: Vec<Line> = row
                .into_iter()
                .map(|(_, blocks)| {
                    let mut line = Line::new();
                    for block in blocks {
                        if !line.is_empty() {
                            push(&mut line, "\n", &SpanStyle::default());
                        }
                        join(&mut line, block);
                    }
                    line
                })
                .collect();
            lines.resize(columns, Line::new());
            lines
        });
        self.blocks.push(Block::Table {
            align,
            rows: rows.collect(),
        });
    }

    fn image(&mut self, attributes: &str, style: &SpanStyle) {
        let description = attribute(attributes, "alt").unwrap_or_default();
        let address = attribute(attributes, "src").unwrap_or_default();
        let is_small = ["width", "height"].iter().any(|name| {
            attribute(attributes, name)
                .and_then(|size| size.trim_end_matches("px").parse::<f32>().ok())
                .is_some_and(|size| size < 3.0)
        });
        if is_small {
            return; // only counts visitors
        }
        // Forums and chats use pictures for emoji, and describe them with the character.
        let is_emoji = !description.is_empty()
            && description.chars().count() < 8
            && description
                .chars()
                .all(|char| '\u{2000}' < char || char.is_ascii_digit())
            && !description.chars().all(|char| char.is_ascii_digit());
        if is_emoji {
            return push(&mut self.line, &description, style);
        }
        // Pictures inside the address would fill pages.
        if let Some(address) = safe_address(&address) {
            let style = SpanStyle {
                image: Some(address),
                ..style.clone()
            };
            let description = if description.trim().is_empty() {
                "image".to_owned()
            } else {
                description.split_whitespace().collect::<Vec<_>>().join(" ")
            };
            push(&mut self.line, &description, &style);
        } else {
            self.text(&description, style);
        }
    }

    /// Programs that draw formulas keep the source in TeX beside them.
    fn formula(&mut self, node: usize, style: &SpanStyle) {
        let page = self.page;
        let is_tex = |node: usize| {
            page.name(node) == "annotation"
                && page.attribute(node, "encoding").as_deref() == Some("application/x-tex")
        };
        let text = match page.find(node, is_tex) {
            Some(source) => {
                let is_block = page.find(node, |node| {
                    page.attribute(node, "display").as_deref() == Some("block")
                });
                let mark = if is_block.is_some() { "$$" } else { "$" };
                format!("{mark}{}{mark}", page.raw_text(source).trim())
            }
            None => page.raw_text(node),
        };
        self.text(&text, style);
    }
}

/// Adds a block to a line, without what a line cannot have.
fn join(line: &mut Line, block: Block) {
    match block {
        Block::Paragraph(content) | Block::Heading(_, content) => line.extend(content),
        Block::Code { text, .. } => push(line, &text, &SpanStyle::default()),
        Block::Quote(blocks) => blocks.into_iter().for_each(|block| join(line, block)),
        Block::List { items, .. } => {
            let blocks = items.into_iter().flat_map(|item| item.blocks);
            blocks.for_each(|block| join(line, block));
        }
        Block::Table { rows, .. } => {
            for cell in rows.iter().flatten() {
                push(line, &(plain(cell) + " "), &SpanStyle::default());
            }
        }
        Block::Rule => {}
    }
}

/// Editors for code copy lines with these styles instead of a `<pre>`.
fn is_code(attributes: &str) -> bool {
    attribute(attributes, "style").is_some_and(|style| {
        declaration(&style, "white-space").is_some_and(|value| value.starts_with("pre"))
            && declaration(&style, "font-family").is_some_and(|fonts| fonts.contains("monospace"))
    })
}

fn is_formula(attributes: &str) -> bool {
    attribute(attributes, "class")
        .is_some_and(|class| class.split_whitespace().any(|class| class == "katex"))
}

/// The language of code, which most websites have in a class.
fn language(class: &str) -> Option<String> {
    class.split_whitespace().find_map(|class| {
        ["language-", "lang-", "highlight-source-", "brush:"]
            .iter()
            .find_map(|prefix| class.strip_prefix(prefix))
            .filter(|name| !name.is_empty() && !["none", "plaintext", "text"].contains(name))
            .map(str::to_owned)
    })
}

/// What an element that stands within text does to it.
pub fn inline_style(name: &str, attributes: &str, style: &SpanStyle) -> SpanStyle {
    let mut style = style.clone();
    match name {
        "b" | "strong" => style.bold = true,
        "i" | "em" | "cite" | "dfn" | "var" => style.italic = true,
        "s" | "del" | "strike" => style.strike = true,
        "code" | "kbd" | "samp" | "tt" => style.code = true,
        "a" => style.link = safe_address(&attribute(attributes, "href").unwrap_or_default()),
        _ => {}
    }
    // Text programs use this instead of elements. Google Docs even has `<b>` for text that is not
    // bold.
    if let Some(css) = attribute(attributes, "style") {
        match declaration(&css, "font-weight") {
            Some("bold" | "bolder") => style.bold = true,
            Some("normal" | "lighter") => style.bold = false,
            Some(weight) => {
                if let Ok(weight) = weight.parse::<u32>() {
                    style.bold = 600 <= weight;
                }
            }
            None => {}
        }
        match declaration(&css, "font-style") {
            Some("italic" | "oblique") => style.italic = true,
            Some("normal") => style.italic = false,
            _ => {}
        }
        let line = declaration(&css, "text-decoration")
            .or_else(|| declaration(&css, "text-decoration-line"));
        if line.is_some_and(|line| line.contains("line-through")) {
            style.strike = true;
        }
    }
    style
}

/// The part of the format of Windows' clipboard that was copied. The text before it has the
/// positions, in bytes.
pub fn from_clipboard(data: &[u8]) -> Option<String> {
    let header = &data[..data.len().min(1000)];
    let header = String::from_utf8_lossy(header);
    let number = |name: &str| -> Option<usize> {
        let line = header.lines().find_map(|line| line.strip_prefix(name))?;
        line.trim().parse().ok()
    };
    let range = |start: &str, end: &str| data.get(number(start)?..number(end)?);
    let part = range("StartFragment:", "EndFragment:")
        .or_else(|| range("StartHTML:", "EndHTML:"))
        .filter(|part| !part.is_empty())?;
    Some(String::from_utf8_lossy(part).into_owned())
}

#[cfg(test)]
mod tests {
    use super::{
        super::{Span, write},
        *,
    };

    fn text_span(text: &str) -> Span {
        Span {
            text: text.to_owned(),
            style: SpanStyle::default(),
        }
    }

    fn markdown(html: &str) -> String {
        write::markdown(&read(html))
    }

    #[test]
    fn an_answer_of_a_chatbot_keeps_its_structure() {
        let html = r#"<!--StartFragment--><p data-start="1">Use <strong>one</strong> of these:</p>
            <ol><li><p>First, <code>a_b</code></p><ul><li>inner</li></ul></li><li><p>Second</p></li></ol>
            <pre class="x"><div class="header"><span>rust</span><button>Copy code</button></div>
            <div><code class="hljs language-rust"><span class="k">fn</span> main() {
    <span>a &lt; b</span>
}
</code></div></pre>
            <table><thead><tr><th>Name</th><th style="text-align: right">Size</th></tr></thead>
            <tbody><tr><td>a|b</td><td>1</td></tr></tbody></table><!--EndFragment-->"#;
        assert_eq!(
            markdown(html),
            "Use **one** of these:\n\n1. First, `a_b`\n   - inner\n2. Second\n\n\
             ```rust\nfn main() {\n    a < b\n}\n```\n\n\
             | Name | Size |\n| --- | ---: |\n| a\\|b | 1 |\n"
        );
    }

    #[test]
    fn a_post_of_a_forum_keeps_quotes_links_and_line_breaks() {
        let html = "<table><tr><td><div>User</div></td><td><blockquote><cite>Someone wrote:</cite>\
            <div>Old text</div></blockquote>Answer with <a href='https://example.org/?a=1&amp;b=2'>a \
            link</a><br>next line <img src='smile.png' alt='😀'><img src='https://example.org/p.png' \
            alt='A picture'></td></tr></table>";
        assert_eq!(
            markdown(html),
            "User\n\n> *Someone wrote:*\n>\n> Old text\n\n\
             Answer with [a link](https://example.org/?a=1&b=2)\\\nnext line 😀\
             ![A picture](https://example.org/p.png)\n"
        );
    }

    #[test]
    fn lines_from_a_code_editor_become_code() {
        let html = "<div style=\"color: #ccc;font-family: Consolas, 'Courier New', monospace;\
            white-space: pre;\"><div><span>if a:</span></div><div><span>    b()</span></div></div>";
        assert_eq!(markdown(html), "```\nif a:\n    b()\n```\n");
    }

    #[test]
    fn styles_of_text_programs_count() {
        let html = "<b style='font-weight:normal'><p><span style='font-weight:700'>bold</span> \
            <span style='font-style:italic'>italic</span> <span style=\"text-decoration:line-through\">\
            gone</span> plain</p></b>";
        assert_eq!(markdown(html), "**bold** *italic* ~~gone~~ plain\n");
    }

    #[test]
    fn nothing_that_runs_or_is_hidden_is_kept() {
        let html = "<head><title>T</title><style>p{}</style></head><body><script>alert('<p>x')\
            </script><p hidden>a</p><p style='display: none'>b</p><a href='javascript:x()'>c</a>\
            <img src='https://example.org/count.gif' width=1 height=1><p>end</body>";
        assert_eq!(markdown(html), "c\n\nend\n");
    }

    #[test]
    fn formulas_become_tex() {
        let html = "<p>So <span class='katex'><span class='katex-mathml'><math><semantics><mrow>\
            <mi>x</mi></mrow><annotation encoding='application/x-tex'>x^2</annotation></semantics>\
            </math></span><span class='katex-html' aria-hidden='true'>x2</span></span> grows</p>";
        assert_eq!(plain_text(html), "So $x^2$ grows");
    }

    fn plain_text(html: &str) -> String {
        let blocks = read(html);
        let mut line = Line::new();
        blocks.into_iter().for_each(|block| join(&mut line, block));
        plain(&line)
    }

    #[test]
    fn missing_ends_are_added() {
        let expected = [Block::List {
            start: None,
            items: vec![
                Item {
                    done: Some(true),
                    blocks: vec![Block::Paragraph(vec![text_span("a")])],
                },
                Item {
                    done: None,
                    blocks: vec![Block::Paragraph(vec![text_span("b < c")])],
                },
            ],
        }];
        let html = "<ul><li><input type=checkbox checked> a<li>b < c";
        assert_eq!(read(html), expected);
        assert_eq!(markdown("<p>a<p>b</i></div>c"), "a\n\nbc\n");
    }

    #[test]
    fn the_clipboard_says_where_the_copied_part_is() {
        let html = "<html><body><!--StartFragment--><b>ä</b><!--EndFragment--></body></html>";
        let head = "Version:0.9\r\nStartHTML:0000000105\r\nEndHTML:0000000999\r\n\
                    StartFragment:0000000000\r\nEndFragment:0000000000\r\n";
        let start = head.len() + html.find("<b>").expect("there");
        let end = head.len() + html.find("<!--End").expect("there");
        let head = head
            .replace(
                "StartFragment:0000000000",
                &format!("StartFragment:{start:010}"),
            )
            .replace("EndFragment:0000000000", &format!("EndFragment:{end:010}"));
        let data = format!("{head}{html}");
        assert_eq!(from_clipboard(data.as_bytes()).as_deref(), Some("<b>ä</b>"));
        for broken in ["", "nonsense", "StartFragment:5\r\nEndFragment:3\r\n"] {
            assert_eq!(from_clipboard(broken.as_bytes()), None);
        }
    }

    /// Whatever is on the clipboard, the program must neither end nor stand still.
    #[test]
    fn damaged_and_endless_pages_are_no_problem() {
        let start = std::time::Instant::now();
        for part in [
            "<div>",
            "<",
            "<a href=\"",
            "</p>",
            "<ul><li>",
            "<table><tr><td>",
            "<blockquote>",
            "<!--",
            "<script>",
            "&",
            "<b x='",
            "<p><i>ä",
        ] {
            let _ = markdown(&part.repeat(20_000));
        }
        let html = "<p class='a' style=\"b\">ä &amp; <b>c</b><br/></p><pre><code>x</code></pre>";
        for (index, _) in html.char_indices() {
            let _ = (markdown(&html[..index]), markdown(&html[index..]));
        }
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
