//! Line breaks between the elements, tags and words of an HTML template, on lines too long.
//!
//! A line break renders as a space unless something swallows it, so one goes only:
//!
//! - where there is whitespace already, which it replaces;
//! - where the text beside it, on every path through the template's `if`, `for` and `match`
//!   tags, is the edge of a block or of a flex or grid item, where CSS drops whitespace.
//!
//! An element is taken to be a block, or to lay its children out as items, by its name and
//! by Tailwind's utilities in its `class`. One whose display is unclear (a class that is an
//! expression, a display that varies by breakpoint or by an `if`) counts as inline, where
//! nothing is dropped, and so does one that may be hidden or out of the flow, which leaves the
//! text on its two sides touching. One that Tailwind's `whitespace-pre*` or its `style` keeps
//! whitespace in is left alone, and so are the places `html` leaves as written.
//!
//! Three things cannot be seen from here: a stylesheet's own classes, and what an expression
//! adds to a `class` or among a tag's attributes beyond the display.
//!
//! Two expressions that touch stay touching, since both may render text, and an element with
//! nothing in it stays empty, since `:empty` tells.

use std::collections::HashSet;
use std::ops::Range;

use super::html::{SELF_ENDING, VERBATIM, VOID, tag_name};
use super::{Segment, TagKind, assigns, first_word};

/// Elements displayed as blocks, and those around which whitespace is dropped all the same.
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "br",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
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
    "main",
    "menu",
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
    "tr",
    "ul",
];

/// Elements that have no box of their own, or none until they are opened: what is on their two
/// sides touches.
const BOXLESS: &[&str] = &[
    "area", "base", "datalist", "dialog", "link", "meta", "noembed", "noframes", "noscript",
    "param", "rp", "script", "slot", "source", "style", "template", "title", "track", "wbr",
];

/// Elements that sit in a line of text and hold a block.
const INLINE_BLOCKS: &[&str] = &["button", "select"];

/// Elements that drop the whitespace between their children, whatever the children are.
const STRUCTURES: &[&str] = &[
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
    /// A `call`, whose body renders where the macro puts it.
    Call,
    /// A `block` or `filter`, whose body is decided elsewhere.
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
    /// `break` or `continue`, which leaves the loop's body early.
    Exit,
    Open(Block),
    /// `else`, `else if` or `when`; `last` for the plain `else` that covers every other case.
    Branch {
        last: bool,
    },
    Close,
}

/// What an item is to the element it is a tag of, elements being numbered as they open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Opens(usize),
    Closes,
    /// An element with no contents, or not an HTML tag.
    Alone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    range: Range<usize>,
    shape: Shape,
    role: Role,
    /// The innermost element the place before the item is in.
    within: Option<usize>,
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
    /// Whether, and why, whitespace between its children is dropped.
    container: Option<Container>,
    /// Whitespace in it is kept.
    kept: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Container {
    /// A flex or grid box, whose children are items if they have a box.
    Items,
    /// An element that takes no text, such as a table's row.
    Structure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Element {
        id: usize,
        name: String,
        style: Style,
    },
    Block(Block),
}

/// `source`, indented, with the lines over `width` broken once: each at its shallowest edges,
/// or at the last space that fits, over and over, where it has none. `unit` is the width of one
/// level of indentation. `None` when no line can be broken.
pub(super) fn break_once(
    source: &str,
    segments: &[Segment],
    kept: &[Range<usize>],
    width: usize,
    tab_width: usize,
    unit: usize,
) -> Option<String> {
    let columns = |text: &str| super::columns(text, tab_width);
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
        } else {
            // The column of the place reached, were the line not broken, and what the breaks
            // before it take off.
            let mut column = 0;
            let mut at = start;
            let mut shift = 0isize;
            let mut fits: Option<(&Point, usize)> = None;
            let past = |column: usize, shift: isize| column.saturating_add_signed(shift) > width;
            let mut wrap = |(point, after): (&Point, usize), shift: &mut isize| {
                breaks.push(point.gap.clone());
                *shift = (point.depth * unit) as isize - after as isize;
            };
            for point in here {
                column += columns(&source[at..point.gap.start]);
                let after = column + columns(&source[point.gap.clone()]);
                if past(column, shift)
                    && let Some(last) = fits.take()
                {
                    wrap(last, &mut shift);
                }
                if past(column, shift) {
                    wrap((point, after), &mut shift);
                } else {
                    fits = Some((point, after));
                }
                column = after;
                at = point.gap.end;
            }
            column += columns(&source[at..end]);
            if past(column, shift)
                && let Some(last) = fits
            {
                wrap(last, &mut shift);
            }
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
    let hollow = hollow(source, items);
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
        if next.within.is_some_and(|element| hollow.contains(&element)) {
            continue;
        }
        if next.frozen || source[gap.clone()].contains('\n') || !(gap.is_empty() || blank(index)) {
            continue;
        }
        let beside = before[index].max(after[gaps - 1 - index]);
        // Trimmed whitespace never renders; the rest is a space the line break stands for.
        let swallowed = beside < Beside::Edge
            && !trimmed(index)
            && swallows(
                nearest_text(source, items[..=index].iter().rev()),
                nearest_text(source, items[index + 1..].iter()),
            );
        if !swallowed && (beside > Beside::Ink || !gap.is_empty() || trimmed(index)) {
            out.push(Point {
                gap,
                depth: next.depth,
                edge: beside == Beside::Edge,
            });
        }
    }
    out
}

/// The text nearest a place, in the first of `items` that is not only a tag around it; empty
/// when that is an expression.
fn nearest_text<'s, 'i>(source: &'s str, mut items: impl Iterator<Item = &'i Item>) -> &'s str {
    items
        .find_map(|item| {
            let text = &source[item.range.clone()];
            match item.shape {
                Shape::Ink if text.starts_with('{') => Some(""),
                Shape::Ink => Some(text),
                Shape::Mark { .. } if tag_name(&text[1..]) == "wbr" => Some("\u{200b}"),
                _ => None,
            }
        })
        .unwrap_or_default()
}

/// Whether a line break between `before` and `after` renders as nothing where a space would
/// render as one: beside a zero-width space, which `<wbr>` is, and between two characters of
/// a script written without spaces.
fn swallows(before: &str, after: &str) -> bool {
    const ZERO_WIDTH: &[&str] = &[
        "\u{200b}",
        "&#8203;",
        "&#x200b;",
        "&#x200B;",
        "&ZeroWidthSpace;",
    ];
    let unspaced = |c: char| {
        matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}'
            | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}')
    };
    ZERO_WIDTH
        .iter()
        .any(|space| before.ends_with(space) || after.starts_with(space))
        || before.ends_with(unspaced) && after.starts_with(unspaced)
}

/// The elements that have nothing in them, or, in a template that styles by `:empty`, may
/// have. An expression may render nothing.
fn hollow(source: &str, items: &[Item]) -> HashSet<usize> {
    struct Frame {
        element: Option<usize>,
        /// Whether what has been read of the element, or of the branch, renders something.
        filled: bool,
        /// Whether every branch before did.
        all: bool,
        covered: bool,
        /// Inside a `match`, before its first arm.
        unarmed: bool,
    }
    let styled = source.contains("empty:") || source.contains(":empty");
    let mut hollow = HashSet::new();
    let mut occupied = HashSet::new();
    let mut frames: Vec<Frame> = Vec::new();
    for item in items {
        if item.shape != Shape::Clear && item.role != Role::Closes {
            occupied.extend(item.within);
        }
        let fills = match item.shape {
            Shape::Mark { .. } => match item.role {
                Role::Opens(id) => {
                    if let Some(outer) = frames.last_mut() {
                        outer.filled = true;
                    }
                    frames.push(Frame {
                        element: Some(id),
                        filled: false,
                        all: true,
                        covered: true,
                        unarmed: false,
                    });
                    false
                }
                Role::Closes => {
                    if let Some(Frame {
                        element: Some(id),
                        filled,
                        ..
                    }) = frames.pop()
                        && (!occupied.contains(&id) || styled && !filled)
                    {
                        hollow.insert(id);
                    }
                    false
                }
                Role::Alone => true,
            },
            Shape::Ink => !source[item.range.clone()].starts_with('{'),
            Shape::Clear | Shape::Exit => false,
            Shape::Open(block) => {
                frames.push(Frame {
                    element: None,
                    filled: false,
                    all: matches!(block, Block::If | Block::For | Block::Match),
                    covered: block == Block::Match,
                    unarmed: block == Block::Match,
                });
                false
            }
            Shape::Branch { last } => {
                if let Some(frame) = frames.last_mut() {
                    frame.all &= frame.filled || frame.unarmed;
                    frame.filled = false;
                    frame.unarmed = false;
                    frame.covered |= last;
                }
                false
            }
            Shape::Close => frames
                .pop()
                .is_some_and(|frame| frame.covered && frame.all && frame.filled),
        };
        if fills && let Some(frame) = frames.last_mut() {
            frame.filled = true;
        }
    }
    hollow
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
        if i > start
            && whole(bytes.get(i))
            && whole(start.checked_sub(1).map(|at| &bytes[at]))
            && !swallows(&source[item.range.start..start], &source[i..item.range.end])
        {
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
            // What the loop is left with here is what is beside its end.
            Shape::Exit => {
                now = Beside::Ink;
                if let Some(frame) = frames
                    .iter_mut()
                    .rfind(|frame| frame.block == Some(Block::For))
                {
                    frame.least = Beside::Ink;
                }
            }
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
    /// `EXPRESSION` and the expression, for a tag named by one.
    name: String,
    closing: bool,
    /// Its text, with `EXPRESSION` for each expression in it, and `OPEN`, `BRANCH` and `CLOSE`
    /// for the tags of its blocks.
    text: String,
    quote: Option<u8>,
    /// How many askama blocks are open inside it.
    depth: usize,
}

/// Stands for an expression in a tag.
const EXPRESSION: char = '\u{1}';
/// Stand for the start, the branches and the end of a block in a tag.
const OPEN: char = '\u{2}';
const BRANCH: char = '\u{3}';
const CLOSE: char = '\u{4}';

struct Reader<'s> {
    source: &'s str,
    kept: &'s [Range<usize>],
    items: Vec<Item>,
    stack: Vec<Entry>,
    /// Inside an element whose contents are not HTML, until its end tag.
    verbatim: Option<String>,
    /// Whether the whitespace before the next item is an element's kept contents.
    freeze: bool,
    /// How many elements have been opened.
    elements: usize,
    /// The blocks opened inside an element that keeps its whitespace.
    kept_names: HashSet<String>,
}

/// The template as a sequence of tags and runs of text. `None` when an element or block is
/// not closed where it was opened, so what surrounds a place cannot be told.
fn items(source: &str, segments: &[Segment], kept: &[Range<usize>]) -> Option<Vec<Item>> {
    let mut reader = Reader::new(source, kept);
    reader.read(segments)?;
    Some(reader.items)
}

/// The blocks of `source` opened inside an element whose class or style keeps its whitespace,
/// as far as the template can be read.
pub(super) fn blocks_in_kept_elements(source: &str, segments: &[Segment]) -> HashSet<String> {
    let mut reader = Reader::new(source, &[]);
    let _ = reader.read(segments);
    reader.kept_names
}

/// The block a tag opens.
fn block(word: &str, inner: &str) -> Option<Block> {
    Some(match word {
        "if" => Block::If,
        "for" => Block::For,
        "match" => Block::Match,
        "macro" => Block::Macro,
        "call" => Block::Call,
        "block" | "filter" => Block::Other,
        "let" | "set" if !assigns(inner) => Block::Let,
        _ => return None,
    })
}

impl<'s> Reader<'s> {
    fn new(source: &'s str, kept: &'s [Range<usize>]) -> Self {
        Self {
            source,
            kept,
            items: Vec::new(),
            stack: Vec::new(),
            verbatim: None,
            freeze: false,
            elements: 0,
            kept_names: HashSet::new(),
        }
    }

    /// Reads the whole template; `None` where an element or block does not close as it opened.
    fn read(&mut self, segments: &[Segment]) -> Option<()> {
        let mut reading: Option<Reading> = None;
        let mut comment: Option<usize> = None;
        for (index, segment) in segments.iter().enumerate() {
            let (kind, range, inner) = match segment {
                Segment::Verbatim(range) => {
                    let named = matches!(
                        segments.get(index + 1),
                        Some(Segment::Tag { kind: TagKind::Expression, range: next, .. })
                            if next.start == range.end
                    );
                    self.text(range.clone(), named, &mut reading, &mut comment)?;
                    continue;
                }
                Segment::Raw(range) => {
                    if reading.is_some() {
                        return None;
                    }
                    if comment.is_none() && self.verbatim.is_none() {
                        self.push(range.clone(), Shape::Ink, true);
                    }
                    continue;
                }
                Segment::Tag { kind, range, inner } => (*kind, range, &self.source[inner.clone()]),
            };
            let word = first_word(inner);
            if let Some(tag) = &mut reading {
                match kind {
                    TagKind::Expression
                        if tag.text.is_empty() && tag.name == EXPRESSION.to_string() =>
                    {
                        tag.name.push_str(inner.trim());
                    }
                    TagKind::Expression => tag.text.push(EXPRESSION),
                    TagKind::Comment => {}
                    TagKind::Block if block(word, inner).is_some() => {
                        tag.text.push(OPEN);
                        tag.depth += 1;
                    }
                    TagKind::Block if matches!(word, "else" | "elif" | "when") => {
                        tag.text.push(BRANCH);
                    }
                    TagKind::Block if word.starts_with("end") && word != "endwhen" => {
                        tag.text.push(CLOSE);
                        tag.depth = tag.depth.checked_sub(1)?;
                    }
                    TagKind::Block if matches!(word, "include" | "call") => {
                        tag.text.push(EXPRESSION)
                    }
                    TagKind::Block => {}
                }
                continue;
            }
            if comment.is_some() || self.verbatim.is_some() {
                // A block opened here would have to close here too.
                continue;
            }
            match kind {
                TagKind::Expression => self.push(range.clone(), Shape::Ink, false),
                TagKind::Comment => self.push(range.clone(), Shape::Clear, false),
                TagKind::Block => self.block(range.clone(), word, inner)?,
            }
        }
        (reading.is_none() && comment.is_none()).then_some(())
    }

    /// Whether the place reached is in an element that keeps its whitespace.
    fn in_kept(&self) -> bool {
        self.stack
            .iter()
            .any(|entry| matches!(entry, Entry::Element { style, .. } if style.kept))
    }

    fn push(&mut self, range: Range<usize>, shape: Shape, frozen: bool) {
        self.push_as(range, shape, Role::Alone, frozen);
    }

    fn push_as(&mut self, range: Range<usize>, shape: Shape, role: Role, frozen: bool) {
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
            || self.in_kept()
            || self
                .kept
                .iter()
                .any(|kept| kept.start <= range.start && range.start <= kept.end);
        let within = self.stack.iter().rev().find_map(|entry| match entry {
            Entry::Element { id, .. } => Some(*id),
            Entry::Block(_) => None,
        });
        self.items.push(Item {
            range,
            shape,
            role,
            within,
            depth,
            frozen,
        });
    }

    fn block(&mut self, range: Range<usize>, word: &str, inner: &str) -> Option<()> {
        if let Some(block) = block(word, inner) {
            if word == "block" && self.in_kept() {
                let name = first_word(inner.trim_start()[word.len()..].trim_start());
                self.kept_names.insert(name.to_owned());
            }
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
                "break" | "continue" => Shape::Exit,
                _ => Shape::Ink,
            };
            self.push(range, shape, false);
        }
        Some(())
    }

    /// Reads the HTML in `range`, which an expression follows if `named`, so that a `<` at its
    /// end starts a tag.
    fn text(
        &mut self,
        range: Range<usize>,
        named: bool,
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
            if named
                && self.verbatim.is_none()
                && matches!(bytes[i..range.end], [b'<'] | [b'<', b'/'])
            {
                if let Some(run) = run.take() {
                    self.push(run, Shape::Ink, false);
                }
                *reading = Some(Reading {
                    start: i,
                    name: EXPRESSION.to_string(),
                    closing: i + 1 < range.end,
                    text: String::new(),
                    quote: None,
                    depth: 0,
                });
                return Some(());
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
            let Some(Entry::Element { name, style, .. }) = self.stack.last() else {
                return None;
            };
            if *name != tag.name {
                return None;
            }
            let shape = Shape::Mark {
                before: style.inside,
                after: style.outside,
            };
            self.push_as(range, shape, Role::Closes, false);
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
            .take_while(|entry| !matches!(entry, Entry::Block(Block::Macro | Block::Call)))
            .find_map(|entry| match entry {
                Entry::Element { name, style, .. } => Some((name, style)),
                Entry::Block(_) => None,
            });
        if let Some((name, _)) = parent
            && *name == tag.name
            && SELF_ENDING.contains(&name.as_str())
        {
            // The end of the one before was left out.
            return None;
        }
        let container = parent.and_then(|(_, style)| style.container);
        let style = style(&tag.name, &attributes(&tag.text), container);
        let empty = VOID.contains(&tag.name.as_str()) || tag.text.ends_with('/');
        let shape = Shape::Mark {
            before: style.outside,
            after: if empty { style.outside } else { style.inside },
        };
        if empty {
            self.push(range, shape, false);
            return Some(());
        }
        let id = self.elements;
        self.elements += 1;
        self.push_as(range, shape, Role::Opens(id), false);
        if VERBATIM.contains(&tag.name.as_str()) {
            self.verbatim = Some(tag.name.clone());
            self.freeze = true;
        }
        self.stack.push(Entry::Element {
            id,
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

/// How an element is laid out: by its name, its `class` and `style`, and how its parent lays
/// its children out.
fn style(name: &str, attributes: &[Attribute], parent: Option<Container>) -> Style {
    let mut kept = KEPT.contains(&name);
    let default = if name.starts_with(EXPRESSION) {
        Display::Other
    } else if BLOCKS.contains(&name) {
        Display::Block
    } else if INLINE_BLOCKS.contains(&name) {
        Display::InlineBlock
    } else {
        Display::Inline
    };
    // Hidden, or out of the flow: what is on its two sides may touch.
    let mut loose = BOXLESS.contains(&name);
    // An item does not float.
    let mut floats = false;
    let mut always: Option<Display> = None;
    let mut displays = Vec::new();
    for attribute in attributes {
        match attribute.name.as_str() {
            "class" => {}
            "style" => {
                let value = attribute.value.replace([OPEN, BRANCH, CLOSE], ";");
                for declaration in value.split(';') {
                    let property = declaration
                        .split_once(':')
                        .map_or(declaration, |(name, _)| name);
                    kept |= property.contains("white-space");
                    loose |= property.contains("position");
                    floats |= property.contains("float");
                    if property.contains("display") || property.contains(EXPRESSION) {
                        displays.push(Display::Other);
                    }
                }
                continue;
            }
            "type" => {
                loose |= name == "input"
                    && (attribute.value.contains("hidden") || attribute.value.contains(EXPRESSION));
                continue;
            }
            // `hidden`, and what sets it or the display from a script.
            other => {
                loose |= other == "popover"
                    || other.starts_with("data-show")
                    || other.contains("hidden") && other != "aria-hidden";
                continue;
            }
        }
        for token in tokens(attribute) {
            let text = token.text.as_str();
            let (variants, utility) = match text.rfind(':').filter(|_| !text.ends_with(']')) {
                Some(colon) => (&text[..colon], &text[colon + 1..]),
                None => ("", text),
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
                "hidden" | "absolute" | "fixed" | "sr-only" => {
                    loose = true;
                    kept |= children;
                    continue;
                }
                _ if utility.starts_with("float-") => {
                    floats |= utility != "float-none";
                    kept |= children;
                    continue;
                }
                // `whitespace-{{ mode }}` too.
                "whitespace-" => {
                    kept = true;
                    continue;
                }
                _ if ["pre", "break-spaces", "\u{1}", "[", "("]
                    .iter()
                    .any(|value| {
                        utility
                            .strip_prefix("whitespace-")
                            .is_some_and(|set| set.starts_with(value))
                    })
                    || utility.contains("[white-space:") =>
                {
                    kept = true;
                    continue;
                }
                _ if utility.contains("[position:") || utility.contains("[float:") => {
                    loose = true;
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
                        if !start.ends_with('-') || matches!(start, "inline-" | "table-") =>
                    {
                        Display::Other
                    }
                    _ => continue,
                },
            };
            if children {
                kept = true;
            } else if token.glued {
                displays.push(Display::Other);
            } else if token.conditional || !variants.is_empty() {
                displays.push(display);
            } else {
                always = Some(match always {
                    Some(other) if other != display => Display::Other,
                    _ => display,
                });
            }
        }
    }
    displays.push(always.unwrap_or(default));
    let all = |of: &[Display]| displays.iter().all(|display| of.contains(display));
    let known = !displays.contains(&Display::Other);
    let outside = match parent {
        Some(Container::Structure) => known,
        // A box's child that has a box is an item.
        Some(Container::Items) => known && !loose,
        None => all(&[Display::Block, Display::Items]) && !loose && !floats,
    };
    // What `<details>` holds is in a box of its own, so its display does not reach its children.
    let container = if name != "details" && all(&[Display::Items, Display::InlineItems]) {
        Some(Container::Items)
    } else if STRUCTURES.contains(&name) && all(&[default]) {
        Some(Container::Structure)
    } else {
        None
    };
    Style {
        outside,
        inside: container.is_some()
            || parent.is_some() && outside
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

/// An attribute in the text of a tag.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Attribute {
    /// Lower-cased.
    name: String,
    /// Inside the quotes, if it has any; empty when it has no value.
    value: String,
    /// Whether it is in a block, so it may not be there.
    conditional: bool,
}

/// The attributes in the text of a tag, after its name.
fn attributes(tag: &str) -> Vec<Attribute> {
    let mut out = Vec::new();
    let mut chars = tag.chars().peekable();
    let mut depth = 0usize;
    let mark = |c: char| matches!(c, OPEN | BRANCH | CLOSE);
    let step = |c: char, depth: usize| match c {
        OPEN => depth + 1,
        CLOSE => depth.saturating_sub(1),
        _ => depth,
    };
    while let Some(&c) = chars.peek() {
        if c.is_ascii_whitespace() || c == EXPRESSION || mark(c) {
            depth = step(c, depth);
            chars.next();
            continue;
        }
        let conditional = depth > 0;
        let mut name = String::from(c.to_ascii_lowercase());
        chars.next();
        while let Some(c) = chars.next_if(|&c| !(c == '=' || c.is_ascii_whitespace() || mark(c))) {
            name.push(c.to_ascii_lowercase());
        }
        while chars.next_if(char::is_ascii_whitespace).is_some() {}
        let mut value = String::new();
        if chars.next_if_eq(&'=').is_some() {
            while chars.next_if(char::is_ascii_whitespace).is_some() {}
            let quote = chars.next_if(|&c| c == '"' || c == '\'');
            while let Some(c) = chars.next_if(|&c| match quote {
                Some(quote) => c != quote,
                None => !(c.is_ascii_whitespace() || mark(c)),
            }) {
                depth = step(c, depth);
                value.push(c);
            }
            if quote.is_some() {
                chars.next();
            }
        }
        out.push(Attribute {
            name,
            value,
            conditional,
        });
    }
    out
}

/// A word of a `class`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    text: String,
    /// Whether it is in a block, so it may not be there.
    conditional: bool,
    /// Whether a block's tag splits it from more of the same word, so it may be another one.
    glued: bool,
}

fn tokens(class: &Attribute) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    let mut depth = usize::from(class.conditional);
    // Whether a word is being read, and whether the place touches a word before it.
    let mut reading = false;
    let mut touching = false;
    let mut opened = Vec::new();
    for c in class.value.chars() {
        match c {
            OPEN => {
                opened.push(touching);
                depth += 1;
                reading = false;
            }
            BRANCH => {
                touching = opened.last().copied().unwrap_or_default();
                reading = false;
            }
            CLOSE => {
                touching |= opened.pop().unwrap_or_default();
                depth = depth.saturating_sub(1);
                reading = false;
            }
            _ if c.is_ascii_whitespace() => {
                reading = false;
                touching = false;
            }
            _ => {
                if !reading {
                    if touching && let Some(last) = out.last_mut() {
                        last.glued = true;
                    }
                    out.push(Token {
                        text: String::new(),
                        conditional: depth > 0,
                        glued: touching,
                    });
                }
                reading = true;
                touching = true;
                if let Some(token) = out.last_mut() {
                    token.text.push(c);
                }
            }
        }
    }
    out
}

/// A line over the width.
struct LongLine {
    start: usize,
    /// Where its indentation ends.
    text: usize,
    /// Where its trailing whitespace starts.
    end: usize,
}
