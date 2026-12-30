// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Keep the authored extent while the parser span is live. Only human-readable
//! output needs an excerpt. Editor overlays and structured diagnostics have
//! their own evidence protocols.

use std::collections::HashMap;
use std::path::Path;

use crate::diagnostic::{Diagnostic, Excerpt, SourceLabel, SourceRange};

impl Diagnostic {
    /// A macro body has local line numbers and a first-column offset.
    /// The start is already in file coordinates, so translate only the extent.
    pub(super) fn with_lint_span(self, span: proc_macro2::Span) -> Self {
        let start = span.start();
        let end = span.end();
        let lines = end.line.saturating_sub(start.line);
        let end_column = if lines == 0 {
            self.column + end.column.saturating_sub(start.column).max(1)
        } else {
            end.column + 1
        };
        self.with_lint_end(lines, end_column)
    }

    pub(super) fn with_lint_end(self, lines: usize, end_column: usize) -> Self {
        let range = SourceRange {
            path: self.path.clone(),
            line: self.line,
            column: self.column,
            end_line: self.line + lines,
            end_column,
        };
        self.with_label(SourceLabel {
            range,
            message: String::new(),
            primary: true,
            source: Vec::new(),
        })
    }
}

// Only a bare primary range is internal. Explicit labels already carry
// contextual source, messages and possibly related locations in other files.
fn pending(d: &Diagnostic) -> bool {
    matches!(d.labels.as_slice(), [label] if label.primary && label.message.is_empty() && label.source.is_empty())
}

pub(super) fn discard(diagnostics: &mut [Diagnostic]) {
    for d in diagnostics.iter_mut().filter(|d| pending(d)) {
        d.labels = Vec::new();
    }
}

/// The original diagnostics plus bounded excerpts for terminal output. The
/// source window is private so its offsets can never reach JSON or an editor.
#[derive(Default)]
pub struct LintReport {
    diagnostics: Vec<Diagnostic>,
    excerpts: Vec<Option<Excerpt>>,
}

impl LintReport {
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn into_diagnostics(self) -> Vec<Diagnostic> {
        self.diagnostics
    }

    /// Pair each unmodified diagnostic with its human-readable presentation.
    pub fn iter(&self) -> impl Iterator<Item = (&Diagnostic, impl std::fmt::Display + '_)> {
        self.diagnostics.iter().enumerate().map(|(i, d)| {
            (
                d,
                d.display_with(self.excerpts.get(i).and_then(Option::as_ref)),
            )
        })
    }

    pub(super) fn plain(mut diagnostics: Vec<Diagnostic>) -> Self {
        discard(&mut diagnostics);
        Self {
            diagnostics,
            excerpts: Vec::new(),
        }
    }

    pub(super) fn with_source<'a>(
        mut diagnostics: Vec<Diagnostic>,
        source: impl Fn(&Path) -> Option<&'a str>,
    ) -> Self {
        let mut files = HashMap::new();
        let mut long_lines = HashMap::new();
        let mut excerpts = Vec::with_capacity(diagnostics.len());
        for d in &diagnostics {
            if !d.labels.is_empty() && !pending(d) {
                excerpts.push(None);
                continue;
            }
            let lines = files
                .entry(d.path.as_path())
                .or_insert_with(|| source(&d.path).map(|s| s.lines().collect::<Vec<_>>()));
            let Some(&text) = d.line.checked_sub(1).and_then(|i| lines.as_ref()?.get(i)) else {
                excerpts.push(None);
                continue;
            };
            // Avoid rescanning a generated line once per finding. Byte
            // slicing alone is incorrect for non-ASCII scalar columns.
            let columns = if text.len() > WINDOW {
                long_lines
                    .entry((d.path.as_path(), d.line))
                    .or_insert_with(|| {
                        (!text.is_ascii())
                            .then(|| text.char_indices().map(|(i, _)| i).collect::<Vec<_>>())
                    })
                    .as_deref()
            } else {
                None
            };
            excerpts.push(Some(excerpt(d, text, columns)));
        }
        discard(&mut diagnostics);
        Self {
            diagnostics,
            excerpts,
        }
    }
}

// Keep ordinary lines intact and leave room for the highlighted expression
// and its surroundings on generated or minified lines.
const WINDOW: usize = 120;

fn excerpt(d: &Diagnostic, line: &str, columns: Option<&[usize]>) -> Excerpt {
    let at = d.column.saturating_sub(1);
    let mut offset = at;
    let mut text = String::new();
    let mut body = line;
    let mut clipped = false;
    if line.len() > WINDOW {
        let len = columns.map_or(line.len(), <[usize]>::len);
        let first = if len > WINDOW {
            at.min(len).saturating_sub(WINDOW / 3)
        } else {
            0
        };
        let last = (first + WINDOW).min(len);
        let byte = |i: usize| match columns {
            Some(offsets) => offsets.get(i).copied().unwrap_or(line.len()),
            None => i,
        };
        body = &line[byte(first)..byte(last)];
        if first > 0 {
            text.push_str("… ");
            offset = at - first + 2;
        }
        clipped = last < len;
    }
    text.push_str(body);
    let available = text.chars().count().saturating_sub(offset);
    let length = match d.labels.first().map(|l| &l.range) {
        Some(r) if r.line != r.end_line => text.trim_end().chars().count().saturating_sub(offset),
        Some(r) => r.end_column.saturating_sub(r.column),
        None => 1,
    }
    .min(available);
    if clipped {
        text.push_str(" …");
    }
    Excerpt {
        text,
        offset,
        length,
    }
}
