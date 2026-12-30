// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Keep the authored extent while the parser span is live. Only human-readable
//! output needs an excerpt. Editor overlays and structured diagnostics have
//! their own evidence protocols.

use std::collections::HashMap;
use std::path::Path;

use crate::diagnostic::{Diagnostic, Excerpt, SourceLabel, SourceRange};

impl Diagnostic {
    /// Retain the extent until the snapshot has been turned into excerpts.
    pub(crate) fn at_range(
        range: &SourceRange,
        severity: super::Severity,
        code: &'static str,
        message: &str,
    ) -> Self {
        Self::new(
            &range.path,
            range.line,
            range.column,
            severity,
            code,
            message,
        )
        .with_source_end(range.end_line.saturating_sub(range.line), range.end_column)
    }

    pub(crate) fn at_macro(
        path: &Path,
        inv: &crate::source::MacroInvocation,
        severity: super::Severity,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        let column = inv.name_column + 1;
        Self::new(path, inv.name_line, column, severity, code, message)
            .with_source_end(0, column + inv.name.len())
    }

    /// A macro body has local line numbers and a first-column offset.
    /// The start is already in file coordinates, so translate only the extent.
    pub(crate) fn with_source_span(self, span: proc_macro2::Span) -> Self {
        let start = span.start();
        let end = span.end();
        let lines = end.line.saturating_sub(start.line);
        let end_column = if lines == 0 {
            self.column + end.column.saturating_sub(start.column).max(1)
        } else {
            end.column + 1
        };
        self.with_source_end(lines, end_column)
    }

    pub(crate) fn with_source_end(self, lines: usize, end_column: usize) -> Self {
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

pub(crate) fn discard(diagnostics: &mut [Diagnostic]) {
    for d in diagnostics.iter_mut().filter(|d| pending(d)) {
        d.labels = Vec::new();
    }
}

/// The original diagnostics plus bounded excerpts for terminal output. The
/// source window is private so its offsets can never reach JSON or an editor.
#[derive(Debug, Default)]
pub struct DiagnosticReport {
    diagnostics: Vec<Diagnostic>,
    excerpts: Vec<Option<Excerpt>>,
}

impl DiagnosticReport {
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

    pub(crate) fn plain(mut diagnostics: Vec<Diagnostic>) -> Self {
        discard(&mut diagnostics);
        Self {
            diagnostics,
            excerpts: Vec::new(),
        }
    }

    /// Formatters process files one at a time. Retain only bounded excerpts,
    /// even when a verified rewrite has to wait for other files.
    pub(crate) fn append_file(&mut self, diagnostics: Vec<Diagnostic>, source: Option<&str>) {
        if diagnostics.is_empty() {
            return;
        }
        let file = match source {
            Some(text) => Self::with_source(diagnostics, |_| Some(text)),
            None => Self::plain(diagnostics),
        };
        self.diagnostics.extend(file.diagnostics);
        self.excerpts.extend(file.excerpts);
    }

    pub(crate) fn with_source<'a>(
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
            excerpts.push(Some(excerpt(
                d.column,
                d.labels.first().map(|l| &l.range),
                text,
                columns,
            )));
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

/// Labeled diagnostics can contain several lines of context. Center only
/// the highlighted line on the range; trim the others to the same budget.
pub(super) fn label_excerpt(line: &str, range: Option<&SourceRange>) -> Excerpt {
    let columns = (line.len() > WINDOW && !line.is_ascii())
        .then(|| line.char_indices().map(|(i, _)| i).collect::<Vec<_>>());
    excerpt(
        range.map_or(1, |r| r.column),
        range,
        line,
        columns.as_deref(),
    )
}

fn excerpt(
    column: usize,
    range: Option<&SourceRange>,
    line: &str,
    columns: Option<&[usize]>,
) -> Excerpt {
    let at = column.saturating_sub(1);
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
    let length = match range {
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
