//! Extraction of leading comments from `.proto` files, which are carried over into the generated code as docs.
//!
//! This is deliberately kept separate from the grammar: the parser skips comments as whitespace, as before, and only
//! asks for the comment preceding a definition once it has parsed that definition. To answer that, the source being
//! parsed is lexed (just for comments and string literals) up front, by [`with_source`].
//!
//! A *leading comment* follows `protoc`'s rules: it is the run of comments immediately before a definition, each
//! starting its own line, with no blank line between them or between the last of them and the definition. Comments
//! separated from the definition by a blank line (such as a license header) and trailing comments on the line of a
//! previous definition are not leading comments.

use std::cell::RefCell;

/// A comment in the source.
struct Comment {
    /// The byte offset of the start of the comment (its `//` or `/*`).
    start: usize,
    /// The byte offset just past the end of the comment (the end of its line, or past its `*/`).
    end: usize,
    /// Whether this is a block (`/* */`) comment.
    block: bool,
}

/// The source currently being parsed, and its comments.
struct Source {
    /// The address of the source string being parsed, used to check that the input given to [`leading_comment`] is
    /// part of it (rather than, say, a string being parsed directly by a unit test).
    addr: usize,
    /// A copy of the source.
    text: String,
    /// The comments in the source, in order.
    comments: Vec<Comment>,
}

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
}

/// Runs `f`, which parses `source`, with [`leading_comment`] enabled for inputs that are suffixes of `source`.
pub(crate) fn with_source<T>(source: &str, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<Source>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            SOURCE.with(|s| *s.borrow_mut() = previous);
        }
    }

    let new = Source {
        addr: source.as_ptr() as usize,
        text: source.to_string(),
        comments: lex_comments(source),
    };
    let _restore = Restore(SOURCE.with(|s| s.borrow_mut().replace(new)));
    f()
}

/// Finds all comments in `source`, skipping over string literals (which may contain `//` or `/*`).
fn lex_comments(source: &str) -> Vec<Comment> {
    let bytes = source.as_bytes();
    let mut comments = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                let end = source[i..].find('\n').map_or(bytes.len(), |n| i + n);
                comments.push(Comment {
                    start: i,
                    end,
                    block: false,
                });
                i = end;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                // An unterminated block comment is a syntax error, which the parser reports.
                let Some(n) = source[i + 2..].find("*/") else {
                    break;
                };
                let end = i + 2 + n + 2;
                comments.push(Comment {
                    start: i,
                    end,
                    block: true,
                });
                i = end;
            }
            quote @ (b'"' | b'\'') => {
                // Strings can't span lines, so an unterminated string ends at the end of its line.
                i += 1;
                while i < bytes.len() && bytes[i] != quote && bytes[i] != b'\n' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    comments
}

/// Returns the leading comment of the definition starting at `input`, which must be a suffix of the source passed to
/// [`with_source`] (otherwise, `None` is returned).
///
/// The comment markers are removed, and the comment is sanitized so that it can be included in a Rust doc comment
/// (see [`sanitize`]). Returns `None` if there is no leading comment, or it is empty.
pub(crate) fn leading_comment(input: &str) -> Option<String> {
    SOURCE.with(|s| {
        let s = s.borrow();
        let source = s.as_ref()?;
        let offset = (input.as_ptr() as usize).checked_sub(source.addr)?;
        if offset + input.len() != source.text.len() {
            return None;
        }
        leading_comment_at(&source.text, &source.comments, offset)
    })
}

/// Returns the line and column (both starting at 1, with the column in characters) of the start of `input`, which
/// must be a suffix of the source passed to [`with_source`] (otherwise, `None` is returned).
pub(crate) fn position(input: &str) -> Option<(usize, usize)> {
    SOURCE.with(|s| {
        let s = s.borrow();
        let source = s.as_ref()?;
        let offset = (input.as_ptr() as usize).checked_sub(source.addr)?;
        if offset + input.len() != source.text.len() {
            return None;
        }
        let before = &source.text[..offset];
        let line = before.matches('\n').count() + 1;
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        Some((line, before[line_start..].chars().count() + 1))
    })
}

fn leading_comment_at(text: &str, comments: &[Comment], offset: usize) -> Option<String> {
    let before = comments.partition_point(|c| c.end <= offset);
    let mut pos = offset;
    let mut parts = Vec::new();
    for c in comments[..before].iter().rev() {
        let gap = &text[c.end..pos];
        if !gap.chars().all(char::is_whitespace) || gap.matches('\n').count() > 1 {
            break;
        }
        // The comment must start its line: otherwise it trails some other definition.
        let line_start = text[..c.start].rfind('\n').map_or(0, |n| n + 1);
        if !text[line_start..c.start].trim().is_empty() {
            break;
        }
        parts.push(c);
        pos = c.start;
    }

    let mut lines = Vec::new();
    for c in parts.into_iter().rev() {
        let raw = &text[c.start..c.end];
        if c.block {
            lines.extend(block_comment_lines(&raw[2..raw.len() - 2]));
        } else {
            let line = raw[2..].trim_start_matches('/');
            lines.push(
                line.strip_prefix(' ')
                    .unwrap_or(line)
                    .trim_end()
                    .to_string(),
            );
        }
    }

    // Drop leading and trailing blank lines.
    let first = lines.iter().position(|l| !l.trim().is_empty())?;
    let last = lines.iter().rposition(|l| !l.trim().is_empty())?;
    Some(sanitize(&lines[first..=last].join("\n")))
}

/// Splits the contents of a block comment (between `/*` and `*/`) into lines, removing the decoration commonly used in
/// Javadoc-style comments (a leading `*` on each line) or else the indentation common to all lines.
fn block_comment_lines(contents: &str) -> Vec<String> {
    let lines: Vec<&str> = contents
        .trim_start_matches('*')
        .lines()
        .map(str::trim_end)
        .collect();
    let Some((first, rest)) = lines.split_first() else {
        return Vec::new();
    };

    let mut out = vec![first.trim_start().to_string()];
    let non_blank = || rest.iter().filter(|l| !l.trim().is_empty());
    if non_blank().all(|l| l.trim_start().starts_with('*')) {
        for l in rest {
            let l = l.trim_start().strip_prefix('*').unwrap_or_default();
            out.push(l.strip_prefix(' ').unwrap_or(l).to_string());
        }
    } else {
        let indent = non_blank()
            .map(|l| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        for l in rest {
            out.push(l.get(indent..).unwrap_or(l.trim_start()).to_string());
        }
    }
    out
}

/// Removes characters that can't appear in a Rust doc comment, or that `rustc` warns about: carriage returns (bare
/// CRs are an error in doc comments), other control characters except tabs, and the bidirectional text control
/// characters denied by the `text_direction_codepoint_in_comment` lint.
pub(crate) fn sanitize(text: &str) -> String {
    text.chars()
        .filter(|&c| {
            c == '\n'
                || c == '\t'
                || !(c.is_control()
                    || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the leading comment of the first occurrence of `item` in `source`.
    fn doc(source: &str, item: &str) -> Option<String> {
        let offset = source.find(item).expect("item not found");
        with_source(source, || leading_comment(&source[offset..]))
    }

    #[test]
    fn line_comments() {
        let source = "// First line.\n//   Indented.\n//\n// Last.\nmessage Foo {}";
        assert_eq!(
            doc(source, "message").as_deref(),
            Some("First line.\n  Indented.\n\nLast.")
        );
        assert_eq!(
            doc("/// Triple slash.\nmessage Foo {}", "message").as_deref(),
            Some("Triple slash.")
        );
    }

    #[test]
    fn block_comments() {
        assert_eq!(
            doc("/* Single line. */ message Foo {}", "message").as_deref(),
            Some("Single line.")
        );
        let javadoc = "/**\n * Javadoc style.\n *\n *   Indented.\n */\nmessage Foo {}";
        assert_eq!(
            doc(javadoc, "message").as_deref(),
            Some("Javadoc style.\n\n  Indented.")
        );
        let plain = "  /* First.\n     Second.\n       Third.\n  */\n  message Foo {}";
        assert_eq!(
            doc(plain, "message").as_deref(),
            Some("First.\nSecond.\n  Third.")
        );
        assert_eq!(
            doc("/* Block. */\n// Line.\nmessage Foo {}", "message").as_deref(),
            Some("Block.\nLine.")
        );
    }

    #[test]
    fn detached_and_trailing_comments_are_ignored() {
        // Separated by a blank line.
        assert_eq!(doc("// License.\n\nmessage Foo {}", "message"), None);
        assert_eq!(
            doc("// Detached.\n\n// Attached.\nmessage Foo {}", "message").as_deref(),
            Some("Attached.")
        );
        // Trailing comment on the previous line.
        let source = "message Foo {\n  int32 a = 1; // About a.\n  int32 b = 2;\n}";
        assert_eq!(doc(source, "int32 b"), None);
        let source = "message Foo { // About Foo.\n  int32 a = 1;\n}";
        assert_eq!(doc(source, "int32 a"), None);
        // Not directly before the definition.
        assert_eq!(
            doc(
                "// Comment.\nsyntax = \"proto3\"; message Foo {}",
                "message"
            ),
            None
        );
        // Empty comments.
        assert_eq!(doc("//\n/**/\nmessage Foo {}", "message"), None);
    }

    #[test]
    fn comment_markers_in_strings_are_not_comments() {
        let source = "option foo = \"// not a comment\";\nmessage Foo {}";
        assert_eq!(doc(source, "message"), None);
        let source = "option foo = '/* not a comment';\n// Doc.\nmessage Foo {}";
        assert_eq!(doc(source, "message").as_deref(), Some("Doc."));
    }

    #[test]
    fn inputs_outside_the_source_have_no_comment() {
        let source = "// Doc.\nmessage Foo {}";
        let other = String::from(source);
        assert_eq!(with_source(source, || leading_comment(&other[8..])), None);
        // Not a suffix of the source.
        assert_eq!(
            with_source(source, || leading_comment(&source[8..12])),
            None
        );
        // No source.
        assert_eq!(leading_comment(&source[8..]), None);
    }

    #[test]
    fn sanitizes_comments() {
        assert_eq!(
            doc("// a\u{202E}b\r\u{7}c\td\nmessage Foo {}", "message").as_deref(),
            Some("abc\td")
        );
        assert_eq!(
            doc(
                "// Windows.\r\n// Line endings.\r\nmessage Foo {}",
                "message"
            )
            .as_deref(),
            Some("Windows.\nLine endings.")
        );
    }
}
