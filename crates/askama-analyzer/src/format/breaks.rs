//! Line breaks between the elements, tags and words of an HTML template, on lines too long.
//!
//! A line break renders as a space unless something swallows it, so one goes only:
//!
//! - where there is whitespace already, which it replaces;
//! - where the text beside it, on every path through the template's `if`, `for` and `match`
//!   tags, is the edge of a block or of a flex or grid item, where CSS drops whitespace.
//!
//! An element is taken to be a block, or to lay its children out as items, by its name and
//! by Tailwind's display utilities in its `class`. One whose display is unclear (a class that
//! is an expression, a display that varies by breakpoint) counts as inline, where nothing is
//! dropped; one that Tailwind's `whitespace-pre*` or its `style` keeps whitespace in is left
//! alone, and so are the places `html` leaves as written. A stylesheet's own classes cannot
//! be seen from here.
//!
//! Two expressions that touch stay touching, since both may render text.

use std::ops::Range;

use super::html::{SELF_ENDING, VERBATIM, VOID, tag_name};
use super::{Segment, TagKind, assigns, first_word};

/// Elements displayed as blocks, and those around which whitespace is dropped all the same.
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "blockquote",
    "body",
    "br",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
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
    "head",
    "header",
    "hgroup",
    "hr",
    "html",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "meta",
    "nav",
    "ol",
    "optgroup",
    "option",
    "p",
    "pre",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "ul",
];

/// Elements that sit in a line of text and hold a block.
const INLINE_BLOCKS: &[&str] = &["button", "select"];

/// Elements that drop the whitespace between their children.
const CONTAINERS: &[&str] = &[
    "colgroup", "datalist", "defs", "g", "head", "html", "optgroup", "select", "svg", "symbol",
    "table", "tbody", "tfoot", "thead", "tr",
];

/// Elements outside HTML's rules for whitespace.
const KEPT: &[&str] = &["math", "text"];

/// What reading one way from a place in the template meets first, on every path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Beside {
    /// Something that may render text.
    Ink,
    /// Whitespace, which more whitespace collapses into.
    Space,
    /// The edge of a block or an item, where whitespace is dropped.
    Edge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Block {
    If,
    For,
    Match,
    /// One arm of a `match`.
    Arm,
    Macro,
    /// A `let` or `set` with a body, which renders nothing where it stands.
    Let,
    /// A `block`, `call` or `filter`, whose body or place is decided elsewhere.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// An HTML tag, and whether whitespace is dropped before it and after it.
    Mark {
        before: bool,
        after: bool,
    },
    Ink,
    /// Renders nothing: a comment, a `let`.
    Clear,
    Open(Block),
    /// `else`, `else if` or `when`; `last` for the plain `else` that covers every other case.
    Branch {
        last: bool,
    },
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    range: Range<usize>,
    shape: Shape,
    /// The nesting depth of the place before the item, and of the item's own words.
    depth: usize,
    /// Whether the whitespace before the item is kept.
    frozen: bool,
}

/// A place a line may break: the whitespace to replace, empty where there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Point {
    gap: Range<usize>,
    depth: usize,
    /// At an edge, so breaking here shows the nesting; elsewhere a break only shortens the line.
    edge: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Style {
    /// Whitespace beside the element is dropped.
    outside: bool,
    /// Whitespace at the start and end of its contents is dropped.
    inside: bool,
    /// Its children are items: whitespace between them is dropped.
    container: bool,
    /// Whitespace in it is kept.
    kept: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Element { name: String, style: Style },
    Block(Block),
}

/// `source`, indented, with the lines over `width` broken once: each at its shallowest edges,
/// or at the last space that fits where it has none. `None` when no line can be broken.
pub(super) fn break_once(
    source: &str,
    segments: &[Segment],
    kept: &[Range<usize>],
    width: usize,
    tab_width: usize,
) -> Option<String> {
    let columns = |text: &str| -> usize {
        text.chars()
            .map(|c| if c == '\t' { tab_width } else { 1 })
            .sum()
    };
    let mut start = 0;
    let mut long = Vec::new();
    for line in source.split('\n') {
        let end = start + line.len();
        if columns(line.trim_end()) > width {
            let indent = line.len() - line.trim_start().len();
            long.push(LongLine {
                start,
                text: start + indent,
                end: start + line.trim_end().len(),
            });
        }
        start = end + 1;
    }
    if long.is_empty() {
        return None;
    }
    let points = points(source, &items(source, segments, kept)?);
    let mut breaks: Vec<Range<usize>> = Vec::new();
    for LongLine { start, text, end } in long {
        let from = points.partition_point(|point| point.gap.start <= text);
        let to = points.partition_point(|point| point.gap.end < end);
        let here = points.get(from..to).unwrap_or_default();
        let shallowest = here.iter().filter(|p| p.edge).map(|p| p.depth).min();
        if let Some(depth) = shallowest {
            breaks.extend(
                here.iter()
                    .filter(|point| point.edge && point.depth == depth)
                    .map(|point| point.gap.clone()),
            );
        } else if let Some(point) = here
            .iter()
            .rfind(|point| columns(&source[start..point.gap.start]) <= width)
            .or(here.first())
        {
            breaks.push(point.gap.clone());
        }
    }
    if breaks.is_empty() {
        return None;
    }
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::with_capacity(source.len() + breaks.len() * 16);
    let mut at = 0;
    for gap in breaks {
        out.push_str(&source[at..gap.start]);
        out.push_str(newline);
        at = gap.end;
    }
    out.push_str(&source[at..]);
    Some(out)
}

/// Every place in `source` a line may break, in order.
fn points(source: &str, items: &[Item]) -> Vec<Point> {
    let gap = |index: usize| items[index].range.end..items[index + 1].range.start;
    let blank = |index: usize| {
        let gap = gap(index);
        !gap.is_empty() && source[gap].bytes().all(|b| b.is_ascii_whitespace())
    };
    // Whitespace beside a tag's `-` is trimmed, whatever its amount.
    let trimmed = |index: usize| {
        let gap = gap(index);
        source[..gap.start].ends_with("-%}")
            || source[..gap.start].ends_with("-}}")
            || source[..gap.start].ends_with("-#}")
            || ["{%-", "{{-", "{#-"]
                .iter()
                .any(|open| source[gap.end..].starts_with(open))
    };
    let gaps = items.len().saturating_sub(1);
    let space = |index: usize| blank(index) && !trimmed(index);
    let before = beside(items.iter().map(|item| item.shape), false, |index| {
        index < gaps && space(index)
    });
    let after = beside(items.iter().rev().map(|item| item.shape), true, |index| {
        index < gaps && space(gaps - 1 - index)
    });
    let mut out = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if item.shape == Shape::Ink
            && !item.frozen
            && !source[item.range.clone()].starts_with(['{', '\u{1}'])
        {
            words(source, item, &mut out);
        }
        if index == gaps {
            break;
        }
        let next = &items[index + 1];
        let gap = gap(index);
        if next.frozen || source[gap.clone()].contains('\n') || !(gap.is_empty() || blank(index)) {
            continue;
        }
        let beside = before[index].max(after[gaps - 1 - index]);
        if beside > Beside::Ink || !gap.is_empty() || trimmed(index) {
            out.push(Point {
                gap,
                depth: next.depth,
                edge: beside == Beside::Edge,
            });
        }
    }
    out
}

/// The spaces between the words of a run of text.
fn words(source: &str, item: &Item, out: &mut Vec<Point>) {
    let bytes = source.as_bytes();
    let mut i = item.range.start;
    while i < item.range.end {
        let start = i;
        while i < item.range.end && matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
        let whole = |at: Option<&u8>| at.is_some_and(|b| !b.is_ascii_whitespace());
        if i > start && whole(bytes.get(i)) && whole(start.checked_sub(1).map(|at| &bytes[at])) {
            out.push(Point {
                gap: start..i,
                depth: item.depth,
                edge: false,
            });
        }
        i += 1;
    }
}

/// What is beside the place after each item, reading back over the items before it.
/// `reversed` says the items come last to first, so `Close` opens a block and `Open` ends it.
fn beside(
    shapes: impl Iterator<Item = Shape>,
    reversed: bool,
    space_after: impl Fn(usize) -> bool,
) -> Vec<Beside> {
    struct Frame {
        block: Option<Block>,
        entry: Beside,
        /// The least over the branches that have ended.
        least: Beside,
        branched: bool,
        covered: bool,
    }
    let shapes: Vec<Shape> = shapes.collect();
    // Read backwards, the block a `Close` belongs to is only met later.
    let blocks = closed_blocks(&shapes, reversed);
    let mut frames: Vec<Frame> = Vec::new();
    let mut now = Beside::Ink;
    let mut out = Vec::with_capacity(shapes.len());
    for (index, shape) in shapes.iter().enumerate() {
        let entering = match shape {
            Shape::Open(_) => !reversed,
            Shape::Close => reversed,
            _ => false,
        };
        match *shape {
            Shape::Mark { before, after } => {
                let dropped = if reversed { before } else { after };
                now = if dropped { Beside::Edge } else { Beside::Ink };
            }
            Shape::Ink => now = Beside::Ink,
            Shape::Clear => {}
            Shape::Open(_) | Shape::Close if entering => {
                let block = blocks[index];
                frames.push(Frame {
                    block,
                    entry: now,
                    least: Beside::Edge,
                    branched: false,
                    covered: false,
                });
                now = match block {
                    Some(Block::If) => now,
                    // Nothing between `match` and its first `when` is rendered.
                    Some(Block::Match) if !reversed => Beside::Edge,
                    Some(Block::Match) => now,
                    // A loop's body follows itself, and the others' place is not known here.
                    _ => Beside::Ink,
                };
            }
            Shape::Branch { last } => {
                if let Some(frame) = frames.last_mut() {
                    let first_arm =
                        frame.block == Some(Block::Match) && !frame.branched && !reversed;
                    if !first_arm {
                        frame.least = frame.least.min(now);
                    }
                    frame.branched = true;
                    frame.covered |= last;
                    now = frame.entry;
                }
            }
            Shape::Open(_) | Shape::Close => {
                let Some(frame) = frames.pop() else {
                    now = Beside::Ink;
                    out.push(now);
                    continue;
                };
                now = match frame.block {
                    Some(Block::If | Block::For) => {
                        let least = frame.least.min(now);
                        if frame.covered {
                            least
                        } else {
                            least.min(frame.entry)
                        }
                    }
                    Some(Block::Match) if reversed => frame.least,
                    Some(Block::Match) => frame.least.min(now),
                    Some(Block::Macro | Block::Let) => frame.entry,
                    _ => Beside::Ink,
                };
            }
        }
        if space_after(index) {
            now = now.max(Beside::Space);
        }
        out.push(now);
    }
    out
}

/// The block each `Open` and `Close` is of.
fn closed_blocks(shapes: &[Shape], reversed: bool) -> Vec<Option<Block>> {
    let mut out = vec![None; shapes.len()];
    let mut open: Vec<(usize, Option<Block>)> = Vec::new();
    for (index, shape) in shapes.iter().enumerate() {
        match (shape, reversed) {
            (Shape::Open(block), false) => {
                out[index] = Some(*block);
                open.push((index, Some(*block)));
            }
            (Shape::Close, false) => out[index] = open.pop().and_then(|(_, block)| block),
            (Shape::Close, true) => open.push((index, None)),
            (Shape::Open(block), true) => {
                out[index] = Some(*block);
                if let Some((close, _)) = open.pop() {
                    out[close] = Some(*block);
                }
            }
            _ => {}
        }
    }
    out
}

/// An HTML tag being read.
struct Reading {
    start: usize,
    name: String,
    closing: bool,
    /// Its text, with `EXPRESSION` for each expression in it and a space for any other tag.
    text: String,
    quote: Option<u8>,
    /// How many askama blocks are open inside it.
    depth: usize,
}

/// Stands for an expression in an attribute's value.
const EXPRESSION: char = '\u{1}';

struct Reader<'s> {
    source: &'s str,
    kept: &'s [Range<usize>],
    items: Vec<Item>,
    stack: Vec<Entry>,
    /// Inside an element whose contents are not HTML, until its end tag.
    verbatim: Option<String>,
    /// Whether the whitespace before the next item is an element's kept contents.
    freeze: bool,
}

/// The template as a sequence of tags and runs of text. `None` when an element or block is
/// not closed where it was opened, so what surrounds a place cannot be told.
fn items(source: &str, segments: &[Segment], kept: &[Range<usize>]) -> Option<Vec<Item>> {
    let mut reader = Reader {
        source,
        kept,
        items: Vec::new(),
        stack: Vec::new(),
        verbatim: None,
        freeze: false,
    };
    let mut reading: Option<Reading> = None;
    let mut comment: Option<usize> = None;
    for segment in segments {
        let (kind, range, inner) = match segment {
            Segment::Verbatim(range) => {
                reader.text(range.clone(), &mut reading, &mut comment)?;
                continue;
            }
            Segment::Raw(range) => {
                if reading.is_some() {
                    return None;
                }
                if comment.is_none() && reader.verbatim.is_none() {
                    reader.push(range.clone(), Shape::Ink, true);
                }
                continue;
            }
            Segment::Tag { kind, range, inner } => (*kind, range, &source[inner.clone()]),
        };
        let word = first_word(inner);
        if let Some(tag) = &mut reading {
            tag.text.push(match kind {
                TagKind::Expression => EXPRESSION,
                TagKind::Block | TagKind::Comment => ' ',
            });
            if kind == TagKind::Block {
                if block(word, inner).is_some() {
                    tag.depth += 1;
                } else if word.starts_with("end") {
                    tag.depth = tag.depth.checked_sub(1)?;
                }
            }
            continue;
        }
        if comment.is_some() || reader.verbatim.is_some() {
            // A block opened here would have to close here too.
            continue;
        }
        match kind {
            TagKind::Expression => reader.push(range.clone(), Shape::Ink, false),
            TagKind::Comment => reader.push(range.clone(), Shape::Clear, false),
            TagKind::Block => reader.block(range.clone(), word, inner)?,
        }
    }
    (reading.is_none() && comment.is_none()).then_some(reader.items)
}

/// The block a tag opens.
fn block(word: &str, inner: &str) -> Option<Block> {
    Some(match word {
        "if" => Block::If,
        "for" => Block::For,
        "match" => Block::Match,
        "macro" => Block::Macro,
        "block" | "call" | "filter" => Block::Other,
        "let" | "set" if !assigns(inner) => Block::Let,
        _ => return None,
    })
}

impl Reader<'_> {
    fn push(&mut self, range: Range<usize>, shape: Shape, frozen: bool) {
        let depth = match shape {
            // A `match`'s arms are one level in from it, and their bodies two.
            Shape::Branch { .. } | Shape::Close
                if self.stack.last() == Some(&Entry::Block(Block::Arm)) =>
            {
                self.stack.len() - 1
            }
            _ => self.stack.len(),
        };
        let frozen = frozen
            || std::mem::take(&mut self.freeze)
            || self
                .stack
                .iter()
                .any(|entry| matches!(entry, Entry::Element { style, .. } if style.kept))
            || self
                .kept
                .iter()
                .any(|kept| kept.start <= range.start && range.start <= kept.end);
        self.items.push(Item {
            range,
            shape,
            depth,
            frozen,
        });
    }

    fn block(&mut self, range: Range<usize>, word: &str, inner: &str) -> Option<()> {
        if let Some(block) = block(word, inner) {
            self.push(range, Shape::Open(block), false);
            self.stack.push(Entry::Block(block));
        } else if matches!(word, "else" | "elif" | "when") {
            let rest = inner.trim_start()[word.len()..].trim_start();
            let last = word == "else" && first_word(rest) != "if";
            self.push(range, Shape::Branch { last }, false);
            match self.stack.last()? {
                Entry::Block(Block::Match) => self.stack.push(Entry::Block(Block::Arm)),
                Entry::Block(Block::If | Block::For | Block::Arm) => {}
                _ => return None,
            }
        } else if word == "endwhen" {
            // The arm's end is where the next one starts, which is what counts here.
            self.push(range, Shape::Clear, false);
        } else if word.starts_with("end") {
            self.push(range, Shape::Close, false);
            if self.stack.last() == Some(&Entry::Block(Block::Arm)) {
                self.stack.pop();
            }
            let Entry::Block(_) = self.stack.pop()? else {
                return None;
            };
        } else {
            let shape = match word {
                "let" | "set" | "decl" | "declare" | "import" | "extends" => Shape::Clear,
                _ => Shape::Ink,
            };
            self.push(range, shape, false);
        }
        Some(())
    }

    /// Reads the HTML in `range`.
    fn text(
        &mut self,
        range: Range<usize>,
        reading: &mut Option<Reading>,
        comment: &mut Option<usize>,
    ) -> Option<()> {
        let bytes = self.source.as_bytes();
        let mut run: Option<Range<usize>> = None;
        let mut i = range.start;
        while i < range.end {
            let b = bytes[i];
            if let Some(start) = *comment {
                if bytes[i..range.end].starts_with(b"-->") {
                    i += 3;
                    *comment = None;
                    self.push(start..i, Shape::Clear, false);
                } else {
                    i += 1;
                }
                continue;
            }
            if let Some(tag) = reading {
                i += 1;
                match tag.quote {
                    Some(q) if b == q => tag.quote = None,
                    None if b == b'"' || b == b'\'' => tag.quote = Some(b),
                    None if b == b'>' => {
                        let tag = reading.take()?;
                        self.tag(tag, i)?;
                        continue;
                    }
                    _ => {}
                }
                tag.text.push(char::from(b));
                continue;
            }
            let closing = b == b'<' && bytes.get(i + 1) == Some(&b'/');
            let name = if b == b'<' {
                tag_name(&self.source[i + 1 + usize::from(closing)..])
            } else {
                String::new()
            };
            if let Some(open) = &self.verbatim {
                if !closing || name != *open {
                    i += 1;
                    continue;
                }
                self.verbatim = None;
            }
            let opens =
                closing && !name.is_empty() || name.starts_with(|c: char| c.is_ascii_alphabetic());
            let other = b == b'<' && matches!(bytes.get(i + 1), Some(b'!' | b'?'));
            if opens || other {
                if let Some(run) = run.take() {
                    self.push(run, Shape::Ink, false);
                }
                if bytes[i..range.end].starts_with(b"<!--") {
                    *comment = Some(i);
                    i += 4;
                    continue;
                }
                let skip = 1 + usize::from(closing || other) + name.len();
                *reading = Some(Reading {
                    start: i,
                    name,
                    closing,
                    text: String::new(),
                    quote: None,
                    depth: 0,
                });
                i += skip;
                continue;
            }
            if !b.is_ascii_whitespace() {
                match &mut run {
                    Some(run) => run.end = i + 1,
                    None => run = Some(i..i + 1),
                }
            }
            i += 1;
        }
        if let Some(run) = run {
            self.push(run, Shape::Ink, false);
        }
        Some(())
    }

    /// An HTML tag that has been read, up to `end`.
    fn tag(&mut self, tag: Reading, end: usize) -> Option<()> {
        if tag.depth != 0 {
            return None;
        }
        let range = tag.start..end;
        if tag.closing {
            let Some(Entry::Element { name, style }) = self.stack.last() else {
                return None;
            };
            if *name != tag.name {
                return None;
            }
            let shape = Shape::Mark {
                before: style.inside,
                after: style.outside,
            };
            self.push(range, shape, false);
            self.stack.pop();
            return Some(());
        }
        if tag.name.is_empty() {
            // A doctype.
            let shape = Shape::Mark {
                before: true,
                after: true,
            };
            self.push(range, shape, false);
            return Some(());
        }
        // A fragment of its own: what is around a macro's or a call's body is not known.
        let parent = self
            .stack
            .iter()
            .rev()
            .take_while(|entry| **entry != Entry::Block(Block::Macro))
            .find_map(|entry| match entry {
                Entry::Element { name, style } => Some((name, style)),
                Entry::Block(_) => None,
            });
        if let Some((name, _)) = parent
            && *name == tag.name
            && SELF_ENDING.contains(&name.as_str())
        {
            // The end of the one before was left out.
            return None;
        }
        let in_container = parent.is_some_and(|(_, style)| style.container);
        let style = style(&tag.name, &tag.text, in_container);
        let empty = VOID.contains(&tag.name.as_str()) || tag.text.ends_with('/');
        let shape = Shape::Mark {
            before: style.outside,
            after: if empty { style.outside } else { style.inside },
        };
        self.push(range, shape, false);
        if empty {
            return Some(());
        }
        if VERBATIM.contains(&tag.name.as_str()) {
            self.verbatim = Some(tag.name.clone());
            self.freeze = true;
        }
        self.stack.push(Entry::Element {
            name: tag.name,
            style,
        });
        Some(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Display {
    Block,
    /// `flex` or `grid`.
    Items,
    InlineBlock,
    /// `inline-flex` or `inline-grid`.
    InlineItems,
    Inline,
    /// Laid out some other way, or not known.
    Other,
}

/// How an element is laid out: by its name, the `class` and `style` in the text of its tag,
/// and whether its parent lays it out as an item.
fn style(name: &str, tag: &str, item: bool) -> Style {
    let mut kept = KEPT.contains(&name);
    let default = if BLOCKS.contains(&name) {
        Display::Block
    } else if INLINE_BLOCKS.contains(&name) {
        Display::InlineBlock
    } else {
        Display::Inline
    };
    let mut always: Option<Display> = None;
    let mut hidden = false;
    let mut sometimes = Vec::new();
    for token in attribute(tag, "class")
        .unwrap_or_default()
        .split_ascii_whitespace()
    {
        let (variants, utility) = match token.rfind(':').filter(|_| !token.ends_with(']')) {
            Some(colon) => (&token[..colon], &token[colon + 1..]),
            None => ("", token),
        };
        let utility = utility.trim_matches('!');
        // Utilities for the children: what they set is not looked for on the children.
        let children = variants.contains('*') || variants.contains('&');
        let display = match utility {
            "block" | "flow-root" | "list-item" => Display::Block,
            "flex" | "grid" => Display::Items,
            "inline-block" => Display::InlineBlock,
            "inline-flex" | "inline-grid" => Display::InlineItems,
            "inline" => Display::Inline,
            "contents" | "table" | "inline-table" => Display::Other,
            "hidden" if variants.is_empty() => {
                hidden = true;
                continue;
            }
            "whitespace-pre"
            | "whitespace-pre-wrap"
            | "whitespace-pre-line"
            | "whitespace-break-spaces" => {
                kept = true;
                continue;
            }
            _ if utility.contains("[white-space:") => {
                kept = true;
                continue;
            }
            _ if utility.contains("[display:") => Display::Other,
            _ if utility.starts_with("table-")
                && !matches!(utility, "table-auto" | "table-fixed") =>
            {
                Display::Other
            }
            _ => match utility.split_once(EXPRESSION) {
                // `gap-{{ n }}` cannot be a display; `{{ class }}` can.
                Some((start, _))
                    if !start.ends_with('-')
                        || matches!(start, "whitespace-" | "inline-" | "table-") =>
                {
                    Display::Other
                }
                _ => continue,
            },
        };
        if children {
            kept = true;
        } else if variants.is_empty() {
            always = Some(match always {
                Some(other) if other != display => Display::Other,
                _ => display,
            });
        } else {
            sometimes.push(display);
        }
    }
    let inline = attribute(tag, "style").unwrap_or_default();
    if inline.contains("white-space") {
        kept = true;
    }
    if inline.contains("display") {
        sometimes.push(Display::Other);
    }
    let mut displays = sometimes;
    if let Some(always) = always {
        displays.push(always);
    } else if !hidden || displays.is_empty() {
        displays.push(default);
    }
    let all = |of: &[Display]| displays.iter().all(|display| of.contains(display));
    // A container makes a block of each child that has a box.
    let outside =
        all(&[Display::Block, Display::Items]) || item && !displays.contains(&Display::Other);
    let container = all(&[Display::Items, Display::InlineItems])
        || CONTAINERS.contains(&name) && all(&[default]);
    Style {
        outside,
        inside: outside
            || container
            || all(&[
                Display::Block,
                Display::Items,
                Display::InlineBlock,
                Display::InlineItems,
            ]),
        container,
        kept,
    }
}

/// The value of an attribute in the text of a tag, after its name.
fn attribute<'t>(tag: &'t str, name: &str) -> Option<&'t str> {
    let mut rest = tag;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == EXPRESSION);
        let end = rest.find(|c: char| c == '=' || c.is_ascii_whitespace())?;
        let found = rest[..end].eq_ignore_ascii_case(name);
        rest = rest[end..].trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let (value, after) = match value.chars().next()? {
            quote @ ('"' | '\'') => value[1..].split_once(quote)?,
            _ => value
                .split_once(|c: char| c.is_ascii_whitespace())
                .unwrap_or((value, "")),
        };
        if found {
            return Some(value);
        }
        rest = after;
    }
}

/// A line over the width.
struct LongLine {
    start: usize,
    /// Where its indentation ends.
    text: usize,
    /// Where its trailing whitespace starts.
    end: usize,
}
