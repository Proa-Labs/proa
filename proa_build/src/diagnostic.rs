// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Linked descriptors carry one-based positions, without an end span. Keep
//! one caret and a bounded excerpt in the error, never an open file handle.

use std::fmt;
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SourcePoint {
    text: String,
    indent: usize,
}

impl SourcePoint {
    pub(crate) fn new(line: &str, column: usize) -> Option<Self> {
        let offset = column.checked_sub(1)?;
        let start = if line.len() > 120 && line.chars().nth(120).is_some() {
            offset.saturating_sub(40)
        } else {
            0
        };
        let mut chars = line.chars().skip(start);
        let mut text = if start > 0 {
            "… ".to_owned()
        } else {
            String::new()
        };
        let mut indent = None;
        for index in 0..120 {
            let Some(c) = chars.next() else { break };
            if index == offset - start {
                indent = Some(text.width());
            }
            match c {
                '\t' => text.push_str("    "),
                '\u{061c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}' => text.push('\u{fffd}'),
                c if c.is_control() => text.push('\u{fffd}'),
                c => text.push(c),
            }
        }
        if chars.next().is_some() {
            text.push_str(" …");
        }
        Some(Self {
            text,
            indent: indent?,
        })
    }

    pub(crate) fn render(
        &self,
        f: &mut fmt::Formatter<'_>,
        line: usize,
        width: usize,
    ) -> fmt::Result {
        write!(
            f,
            "\n{:width$} |\n{line} | {}\n{:width$} | {:indent$}^\n{:width$} |",
            "",
            self.text,
            "",
            "",
            "",
            indent = self.indent
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_keeps_display_width_and_ignores_invalid_positions() {
        let point = SourcePoint::new("\t界e\u{301}\x1bxyz", 6).unwrap();
        assert_eq!(point.text, "    界e\u{301}�xyz");
        assert_eq!(point.indent, 8);
        assert!(SourcePoint::new("hi", 0).is_none());
        assert!(SourcePoint::new("hi", usize::MAX).is_none());
        let point =
            SourcePoint::new(&format!("{}x{}", "界".repeat(200), "a".repeat(500)), 201).unwrap();
        assert!(point.text.starts_with("… ") && point.text.ends_with(" …"));
        assert_eq!(point.indent, 82);
    }
}
