//! A small line-based Markdown styler (SPEC.md section 6). The text is never
//! changed or hidden: markers stay visible but dimmed. Only fenced code blocks
//! and front matter carry state from one line to the next. It does not aim
//! for full CommonMark; unfinished syntax such as a lone `**` stays plain.

// Byte positions index the line, its styles and the "taken" marks in step, so
// index loops read more plainly here than zipped iterators.
#![allow(clippy::needless_range_loop)]

use crate::grid::Style;

/// What a line starts inside of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Block {
    #[default]
    Normal,
    /// Inside a fenced code block opened by `len` of `ch` (` or ~).
    Fence { ch: u8, len: usize },
    /// Inside YAML front matter at the top of the file.
    FrontMatter,
}

/// A list item's parts, as byte offsets in the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    /// Leading spaces.
    pub indent: usize,
    /// The marker: `-`, `*`, `+`, or a number with `.` or `)`.
    pub marker: String,
    /// The number, for ordered lists.
    pub number: Option<u64>,
    /// `Some(checked)` for a task item (`[ ]` or `[x]`).
    pub task: Option<bool>,
    /// Where the item's text starts (after the marker, its space and any box).
    pub text_start: usize,
}

impl ListItem {
    /// Width of the marker and its space, for Tab and Shift+Tab.
    pub fn marker_width(&self) -> usize {
        self.marker.len() + 1
    }
}

/// Recognise a list item at the start of `line`.
pub fn list_item(line: &str) -> Option<ListItem> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    let (marker, number) = if let Some(c) = rest.chars().next().filter(|c| "-*+".contains(*c)) {
        (c.to_string(), None)
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || digits > 9 {
            return None;
        }
        let delim = *rest.as_bytes().get(digits)?;
        if delim != b'.' && delim != b')' {
            return None;
        }
        (rest[..=digits].to_string(), rest[..digits].parse().ok())
    };
    let after = &rest[marker.len()..];
    // The marker needs a space after it, or the line ends there.
    if !(after.is_empty() || after.starts_with(' ')) {
        return None;
    }
    let mut text_start = indent + marker.len() + after.len().min(1);
    let mut task = None;
    let tail = &line[text_start..];
    for (box_text, checked) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
        if let Some(t) = tail.strip_prefix(box_text)
            && (t.is_empty() || t.starts_with(' '))
        {
            task = Some(checked);
            text_start += box_text.len() + t.len().min(1);
        }
    }
    Some(ListItem {
        indent,
        marker,
        number,
        task,
        text_start,
    })
}

/// The block state after `line`, given the state before it. `first` says
/// whether this is the file's first line (front matter can only start there).
pub fn next_block(state: Block, line: &str, first: bool) -> Block {
    match state {
        Block::FrontMatter => {
            let t = line.trim_end();
            if t == "---" || t == "..." {
                Block::Normal
            } else {
                Block::FrontMatter
            }
        }
        Block::Fence { ch, len } => match fence(line) {
            Some((c, l, info)) if c == ch && l >= len && info.trim().is_empty() => Block::Normal,
            _ => state,
        },
        Block::Normal => {
            if first && line.trim_end() == "---" {
                return Block::FrontMatter;
            }
            match fence(line) {
                Some((ch, len, _)) => Block::Fence { ch, len },
                None => Block::Normal,
            }
        }
    }
}

/// A fence line: up to three spaces, then three or more ` or ~. Returns the
/// character, the run length and the rest of the line.
fn fence(line: &str) -> Option<(u8, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let ch = *rest.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = rest.bytes().take_while(|&b| b == ch).count();
    if len < 3 {
        return None;
    }
    let info = &rest[len..];
    // A backtick fence's info string cannot contain backticks.
    if ch == b'`' && info.contains('`') {
        return None;
    }
    Some((ch, len, info))
}

/// The style of every byte of `line`, which starts in block state `state`.
pub fn style_line(line: &str, state: Block, first: bool) -> Vec<Style> {
    let n = line.len();
    let dim = Style::DIM;
    let code = Style {
        code: true,
        ..Style::default()
    };
    match state {
        Block::FrontMatter => return vec![dim; n],
        Block::Fence { .. } => return vec![code; n],
        Block::Normal => {
            if first && line.trim_end() == "---" {
                return vec![dim; n];
            }
            if fence(line).is_some() {
                return vec![code; n];
            }
        }
    }
    let mut styles = vec![Style::default(); n];
    let trimmed = line.trim_start_matches(' ');
    let indent = n - trimmed.len();
    // Thematic break: three or more of - * _ with only spaces between.
    let compact: String = trimmed.chars().filter(|c| *c != ' ').collect();
    if indent <= 3
        && compact.len() >= 3
        && (compact.chars().all(|c| c == '-')
            || compact.chars().all(|c| c == '*')
            || compact.chars().all(|c| c == '_'))
    {
        return vec![dim; n];
    }
    // Heading: up to three spaces, 1 to 6 #, then a space or the end.
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if indent <= 3 && (1..=6).contains(&hashes) {
        let after = &trimmed[hashes..];
        if after.is_empty() || after.starts_with(' ') {
            let text_start = indent + hashes;
            for s in &mut styles[..text_start] {
                *s = dim;
            }
            inline(line, text_start, &mut styles);
            for s in &mut styles[text_start..] {
                s.bold = true;
            }
            return styles;
        }
    }
    // Block quote: the whole line is dim.
    if indent <= 3 && trimmed.starts_with('>') {
        return vec![dim; n];
    }
    let mut text_start = 0;
    if let Some(item) = list_item(line) {
        for s in &mut styles[..item.text_start] {
            *s = dim;
        }
        text_start = item.text_start;
        if item.task == Some(true) {
            // A completed task's text is dimmed.
            inline(line, text_start, &mut styles);
            for s in &mut styles[text_start..] {
                s.dim = true;
            }
            return styles;
        }
    }
    inline(line, text_start, &mut styles);
    styles
}

/// Style inline syntax in `line[from..]`: code spans, links, bold, italic,
/// strikethrough.
fn inline(line: &str, from: usize, styles: &mut [Style]) {
    let b = line.as_bytes();
    // Bytes inside code spans or link URLs: no other styling there.
    let mut taken = vec![false; b.len()];
    for i in 0..from {
        taken[i] = true;
    }
    // Code spans: a run of backticks closed by a run of the same length.
    let mut i = from;
    while i < b.len() {
        if b[i] != b'`' {
            i += 1;
            continue;
        }
        let run = b[i..].iter().take_while(|&&c| c == b'`').count();
        let mut j = i + run;
        let mut close = None;
        while j < b.len() {
            if b[j] == b'`' {
                let r = b[j..].iter().take_while(|&&c| c == b'`').count();
                if r == run {
                    close = Some(j);
                    break;
                }
                j += r;
            } else {
                j += 1;
            }
        }
        match close {
            Some(c) => {
                for k in i..c + run {
                    styles[k].code = true;
                    taken[k] = true;
                }
                i = c + run;
            }
            None => i += run,
        }
    }
    // Links: [text](url). Text underlined, brackets and URL dim.
    let mut i = from;
    while i < b.len() {
        if b[i] != b'[' || taken[i] {
            i += 1;
            continue;
        }
        let Some(close) = (i + 1..b.len()).find(|&k| b[k] == b']' && !taken[k]) else {
            break;
        };
        if b.get(close + 1) != Some(&b'(') {
            i += 1;
            continue;
        }
        let Some(paren) = (close + 2..b.len()).find(|&k| b[k] == b')') else {
            i += 1;
            continue;
        };
        if close == i + 1 {
            i += 1;
            continue;
        }
        styles[i].dim = true;
        for k in i + 1..close {
            styles[k].underline = true;
        }
        for k in close..=paren {
            styles[k].dim = true;
            taken[k] = true;
        }
        taken[i] = true;
        i = paren + 1;
    }
    // Emphasis, longest markers first so ** is not read as two *.
    for (marker, style) in [
        ("**", Emph::Bold),
        ("__", Emph::Bold),
        ("~~", Emph::Strike),
        ("*", Emph::Italic),
        ("_", Emph::Italic),
    ] {
        emphasis(line, marker, style, from, &mut taken, styles);
    }
}

#[derive(Clone, Copy)]
enum Emph {
    Bold,
    Italic,
    Strike,
}

/// Pair up `marker`s: an opener is followed by a non-space, a closer is
/// preceded by one. Underscores do not work inside words (`snake_case`).
fn emphasis(
    line: &str,
    marker: &str,
    kind: Emph,
    from: usize,
    taken: &mut [bool],
    styles: &mut [Style],
) {
    let b = line.as_bytes();
    let m = marker.len();
    let underscore = marker.starts_with('_');
    let is_marker_at = |i: usize, taken: &[bool]| {
        i + m <= b.len()
            && &b[i..i + m] == marker.as_bytes()
            && (i..i + m).all(|k| !taken[k])
            // A single * or _ must not be part of a longer run.
            && (m > 1 || (b.get(i + 1) != Some(&b[i]) && (i == 0 || b[i - 1] != b[i])))
    };
    let word = |i: Option<usize>| {
        i.and_then(|i| b.get(i))
            .is_some_and(|c| c.is_ascii_alphanumeric())
    };
    let mut i = from;
    while i < b.len() {
        if !is_marker_at(i, taken) {
            i += 1;
            continue;
        }
        let opens = b.get(i + m).is_some_and(|c| !c.is_ascii_whitespace())
            && !(underscore && word(i.checked_sub(1)));
        if !opens {
            i += m;
            continue;
        }
        let mut j = i + m + 1;
        let mut close = None;
        while j < b.len() {
            if is_marker_at(j, taken)
                && !b[j - 1].is_ascii_whitespace()
                && !(underscore && word(Some(j + m)))
            {
                close = Some(j);
                break;
            }
            j += 1;
        }
        let Some(c) = close else {
            // Unfinished: leave it as plain text.
            i += m;
            continue;
        };
        for k in (i..i + m).chain(c..c + m) {
            styles[k].dim = true;
            taken[k] = true;
        }
        for s in &mut styles[i + m..c] {
            match kind {
                Emph::Bold => s.bold = true,
                Emph::Italic => s.italic = true,
                Emph::Strike => s.strike = true,
            }
        }
        i = c + m;
    }
}

/// The hanging indent for a line's wrapped rows: list items line up with
/// their text.
pub fn hanging_indent(line: &str, state: Block) -> usize {
    if state != Block::Normal {
        return 0;
    }
    list_item(line).map_or(0, |item| crate::text::str_width(&line[..item.text_start]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of the styles: D dim, B bold, I italic or underline, S strike,
    /// C code, L link text (underline), . plain.
    fn pic(line: &str) -> String {
        style_line(line, Block::Normal, false)
            .iter()
            .map(|s| {
                if s.code {
                    'C'
                } else if s.dim && !s.bold {
                    'D'
                } else if s.bold {
                    'B'
                } else if s.strike {
                    'S'
                } else if s.underline || s.italic {
                    'I'
                } else {
                    '.'
                }
            })
            .collect()
    }

    #[test]
    fn headings() {
        assert_eq!(pic("## Tuesday"), "DDBBBBBBBB");
        assert_eq!(pic("####### seven"), ".............");
        assert_eq!(pic("#hashtag"), "........");
    }

    #[test]
    fn emphasis_bold_italic_strike() {
        assert_eq!(pic("a **bold** b"), "..DDBBBBDD..");
        assert_eq!(pic("a *it* b"), "..DIID..");
        assert_eq!(pic("~~gone~~"), "DDSSSSDD");
        assert_eq!(pic("__b__ _i_"), "DDBDD.DID");
    }

    #[test]
    fn italic_is_marked_italic_and_links_underlined() {
        let s = style_line("*it* [l](u)", Block::Normal, false);
        assert!(s[1].italic && !s[1].underline);
        assert!(s[6].underline && !s[6].italic);
    }

    #[test]
    fn unfinished_syntax_is_plain() {
        assert_eq!(pic("a lone ** here"), "..............");
        assert_eq!(pic("2 * 3 * 4"), ".........");
        assert_eq!(pic("snake_case_name"), "...............");
        assert_eq!(pic("`open"), ".....");
    }

    #[test]
    fn code_spans_take_nothing_else() {
        assert_eq!(pic("a `*x*` b"), "..CCCCC..");
        assert_eq!(pic("``a`b``"), "CCCCCCC");
    }

    #[test]
    fn links() {
        assert_eq!(pic("[text](http://x)"), "DIIIIDDDDDDDDDDD");
        assert_eq!(pic("[not a link]"), "............");
    }

    #[test]
    fn lists_and_tasks() {
        assert_eq!(pic("- bring the *blue* one"), "DD..........DIIIID....");
        assert_eq!(pic("12. twelve"), "DDDD......");
        assert_eq!(pic("- [ ] todo"), "DDDDDD....");
        let done = style_line("- [x] done", Block::Normal, false);
        assert!(done[6..].iter().all(|s| s.dim), "completed text is dim");
        assert_eq!(pic("-not a list"), "...........");
    }

    #[test]
    fn quotes_and_rules_are_dim() {
        assert_eq!(pic("> quoted"), "DDDDDDDD");
        assert_eq!(pic("---"), "DDD");
        assert_eq!(pic("* * *"), "DDDDD");
    }

    #[test]
    fn fences_and_front_matter_carry_state() {
        let lines = [
            "---",
            "title: x",
            "---",
            "text",
            "```rust",
            "let *a* = 1;",
            "```",
            "after",
        ];
        let mut state = Block::Normal;
        let mut kinds = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let s = style_line(l, state, i == 0);
            kinds.push(if s.iter().all(|s| s.code) && !s.is_empty() {
                'C'
            } else if s.iter().all(|s| s.dim) && !s.is_empty() {
                'D'
            } else {
                '.'
            });
            state = next_block(state, l, i == 0);
        }
        assert_eq!(kinds.iter().collect::<String>(), "DDD.CCC.");
        assert_eq!(state, Block::Normal);
    }

    #[test]
    fn list_item_parts() {
        let i = list_item("  - [x] done").unwrap();
        assert_eq!(
            (i.indent, i.marker.as_str(), i.task, i.text_start),
            (2, "-", Some(true), 8)
        );
        let i = list_item("3) third").unwrap();
        assert_eq!((i.number, i.marker_width(), i.text_start), (Some(3), 3, 3));
        assert_eq!(list_item("-").unwrap().text_start, 1);
        assert!(list_item("1.5 apples").is_none());
        assert_eq!(hanging_indent("- [ ] a task", Block::Normal), 6);
    }

    #[test]
    fn never_panics_and_styles_every_byte() {
        let pieces = [
            "*",
            "**",
            "_",
            "`",
            "~~",
            "[",
            "]",
            "(",
            ")",
            "#",
            "- ",
            "1. ",
            "> ",
            " ",
            "a",
            "é",
            "👩\u{200d}🚀",
            "界",
            "[ ] ",
            "---",
            "```",
        ];
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut state = Block::Normal;
        for i in 0..5_000 {
            let len = (next() % 12) as usize;
            let line: String = (0..len)
                .map(|_| pieces[(next() % pieces.len() as u64) as usize])
                .collect();
            assert_eq!(
                style_line(&line, state, i == 0).len(),
                line.len(),
                "{line:?}"
            );
            let _ = hanging_indent(&line, state);
            state = next_block(state, &line, i == 0);
        }
    }
}
