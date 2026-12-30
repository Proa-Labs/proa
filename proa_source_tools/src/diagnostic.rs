// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::borrow::Cow;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::Serialize;
use unicode_width::UnicodeWidthStr;

pub(crate) mod frames;
pub use frames::DiagnosticReport;

/// Authored source range. Lines and Unicode scalar columns are one-based;
/// the end is exclusive (display widths and editor UTF-16 offsets differ).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceRange {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

impl SourceRange {
    pub fn from_span(path: &Path, span: proc_macro2::Span) -> Self {
        let start = span.start();
        let end = span.end();
        Self {
            path: path.to_owned(),
            line: start.line.max(1),
            column: start.column + 1,
            end_line: end.line.max(1),
            end_column: end.column + 1,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceLine {
    pub number: usize,
    pub text: String,
}

/// Evidence retained with a diagnostic, so output never needs to reread a file.
#[derive(Debug, Clone, Serialize)]
pub struct SourceLabel {
    pub range: SourceRange,
    pub message: String,
    pub primary: bool,
    pub source: Vec<SourceLine>,
}

impl SourceLabel {
    pub fn new(
        range: SourceRange,
        source: &str,
        message: impl Into<String>,
        primary: bool,
    ) -> Self {
        let lines: Vec<_> = source
            .lines()
            .enumerate()
            .filter_map(|(index, text)| {
                let number = index + 1;
                let near_start = number >= range.line.saturating_sub(1)
                    && number <= range.line.saturating_add(2);
                let near_end = number >= range.end_line.saturating_sub(1)
                    && number <= range.end_line.saturating_add(1);
                (near_start || near_end).then(|| SourceLine {
                    number,
                    text: text.to_owned(),
                })
            })
            .collect();
        Self {
            range,
            message: message.into(),
            primary,
            source: lines,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SuggestionApplicability {
    MachineApplicable,
    MaybeIncorrect,
}

#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    pub message: String,
    pub range: SourceRange,
    pub replacement: String,
    pub applicability: SuggestionApplicability,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Severity {
    /// Ordering rank for severity filtering (higher = more severe).
    pub const fn rank(self) -> u8 {
        match self {
            Self::Error => 2,
            Self::Warning => 1,
            Self::Info => 0,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }
}

impl Serialize for Severity {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Diagnostic {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub help: Option<String>,
    pub labels: Vec<SourceLabel>,
    pub notes: Vec<String>,
    pub suggestions: Vec<Suggestion>,
}

impl Diagnostic {
    pub fn new(
        path: impl AsRef<Path>,
        line: usize,
        column: usize,
        severity: Severity,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            line,
            column,
            severity,
            code,
            message: message.into(),
            help: None,
            labels: Vec::new(),
            notes: Vec::new(),
            suggestions: Vec::new(),
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn with_label(mut self, label: SourceLabel) -> Self {
        self.labels.push(label);
        self
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    pub fn with_suggestion(mut self, suggestion: Suggestion) -> Self {
        self.suggestions.push(suggestion);
        self
    }
}

/// A terminal-only window. Offsets here are relative to the excerpt, never
/// substituted for real file coordinates in a diagnostic or editor label.
#[derive(Debug)]
pub(crate) struct Excerpt {
    pub text: String,
    pub offset: usize,
    pub length: usize,
}

impl Diagnostic {
    pub(crate) fn display_with<'a>(
        &'a self,
        excerpt: Option<&'a Excerpt>,
    ) -> impl fmt::Display + 'a {
        std::fmt::from_fn(move |f| self.fmt_with_excerpt(f, excerpt))
    }

    fn fmt_with_excerpt(
        &self,
        f: &mut fmt::Formatter<'_>,
        excerpt: Option<&Excerpt>,
    ) -> fmt::Result {
        writeln!(
            f,
            "{}[{}]: {}",
            self.severity.as_str(),
            self.code,
            self.message
        )?;
        // Use one gutter across every piece of evidence and its help text.
        let last = self
            .labels
            .iter()
            .flat_map(|label| label.source.iter())
            .map(|line| line.number)
            .max()
            .unwrap_or(0)
            .max(self.line);
        let width = last.max(1).ilog10() as usize + 1;
        if self.labels.is_empty() {
            location(f, width, "-->", &self.path, self.line, self.column)?;
            if let Some(excerpt) = excerpt {
                writeln!(f, "{:width$} |", "")?;
                writeln!(
                    f,
                    "{:>width$} | {}",
                    self.line,
                    terminal_source(&excerpt.text)
                )?;
                let marker = underline(&excerpt.text, excerpt.offset, excerpt.length, "^");
                writeln!(f, "{:width$} | {marker}", "")?;
                if self.help.is_some() || !self.notes.is_empty() || !self.suggestions.is_empty() {
                    writeln!(f, "{:width$} |", "")?;
                }
            }
        } else {
            for label in &self.labels {
                render_label(f, label, width)?;
            }
        }
        for note in &self.notes {
            writeln!(f, "{:width$} = note: {note}", "")?;
        }
        if let Some(help) = &self.help {
            writeln!(f, "{:width$} = help: {help}", "")?;
        }
        for suggestion in &self.suggestions {
            writeln!(f, "{:width$} = help: {}", "", suggestion.message)?;
            for line in suggestion.replacement.lines() {
                writeln!(f, "{:width$}         {}", "", terminal_source(line))?;
            }
        }
        Ok(())
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_with_excerpt(f, None)
    }
}

/// Rust spans count Unicode scalars. Split before expanding tabs or measuring
/// display cells, so that wide or combining characters never move the range.
fn split_at_column(text: &str, offset: usize) -> (&str, &str) {
    let byte = text
        .char_indices()
        .nth(offset)
        .map_or(text.len(), |(i, _)| i);
    text.split_at(byte)
}

/// Match rustc's four spaces per tab. Don't let control sequences in authored
/// source move the cursor or reverse the displayed order of the code.
fn terminal_source(text: &str) -> Cow<'_, str> {
    let control = |c: char| {
        c.is_control()
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    if !text.contains(control) {
        return Cow::Borrowed(text);
    }
    let mut safe = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\t' => safe.push_str("    "),
            c if control(c) => safe.push('\u{fffd}'),
            c => safe.push(c),
        }
    }
    Cow::Owned(safe)
}

fn underline(text: &str, offset: usize, length: usize, mark: &str) -> String {
    let (prefix, rest) = split_at_column(text, offset);
    let highlighted = split_at_column(rest, length).0;
    // Source offsets can exceed the maximum width of a format argument.
    let mut marker = " ".repeat(terminal_source(prefix).width());
    marker.push_str(&mark.repeat(terminal_source(highlighted).width().max(1)));
    marker
}

fn location(
    f: &mut fmt::Formatter<'_>,
    width: usize,
    arrow: &str,
    path: &Path,
    line: usize,
    column: usize,
) -> fmt::Result {
    let display;
    let path = if path.is_absolute() {
        display = crate::source::display_path(path);
        display.as_path()
    } else {
        path
    };
    write!(
        f,
        "{:width$}{arrow} {}",
        "",
        terminal_source(&path.to_string_lossy())
    )?;
    if line > 0 {
        write!(f, ":{line}:{column}")?;
    }
    writeln!(f)
}

fn render_label(f: &mut fmt::Formatter<'_>, label: &SourceLabel, width: usize) -> fmt::Result {
    let range = &label.range;
    let arrow = if label.primary { "-->" } else { ":::" };
    location(f, width, arrow, &range.path, range.line, range.column)?;
    writeln!(f, "{:width$} |", "")?;
    let mut previous = None;
    for line in &label.source {
        if previous.is_some_and(|number: usize| line.number > number.saturating_add(1)) {
            writeln!(f, "{:width$} | ...", "")?;
        }
        let highlighted = line.number == range.line;
        let snippet = frames::label_excerpt(&line.text, highlighted.then_some(range));
        writeln!(
            f,
            "{:>width$} | {}",
            line.number,
            terminal_source(&snippet.text)
        )?;
        if highlighted {
            let mark = if label.primary { "^" } else { "-" };
            let marker = underline(&snippet.text, snippet.offset, snippet.length, mark);
            writeln!(f, "{:width$} | {marker} {}", "", label.message)?;
        }
        previous = Some(line.number);
    }
    if !label.source.iter().any(|line| line.number == range.line) {
        writeln!(f, "{:width$} | {}", "", label.message)?;
    }
    writeln!(f, "{:width$} |", "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_rank_orders_error_over_warning_over_info() {
        assert!(Severity::Error.rank() > Severity::Warning.rank());
        assert!(Severity::Warning.rank() > Severity::Info.rank());
    }

    #[test]
    fn severity_serializes_as_lowercase_string() {
        assert_eq!(
            serde_json::to_string(&Severity::Warning).unwrap(),
            "\"warning\""
        );
        assert_eq!(
            serde_json::to_string(&Severity::Error).unwrap(),
            "\"error\""
        );
    }

    #[test]
    fn display_includes_location_code_and_help() {
        let diagnostic = Diagnostic::new(
            Path::new("src/page.rs"),
            4,
            9,
            Severity::Warning,
            "perf/vec",
            "Vec in a render path",
        )
        .with_help("use stack storage");

        let rendered = diagnostic.to_string();
        assert_eq!(
            rendered,
            "warning[perf/vec]: Vec in a render path\n --> src/page.rs:4:9\n  = help: use stack storage\n"
        );
    }

    #[test]
    fn display_omits_help_line_when_absent() {
        let diagnostic = Diagnostic::new(
            Path::new("src/page.rs"),
            1,
            1,
            Severity::Info,
            "render/advisory",
            "advisory",
        );

        assert_eq!(
            diagnostic.to_string(),
            "info[render/advisory]: advisory\n --> src/page.rs:1:1\n"
        );
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;
    #[test]
    fn source_frames_have_primary_related_evidence_and_repairs() {
        let range = SourceRange {
            path: "src/product.md.rs".into(),
            line: 2,
            column: 5,
            end_line: 2,
            end_column: 13,
        };
        let related = SourceRange {
            path: "src/product.html.rs".into(),
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 8,
        };
        let diag = Diagnostic::new(
            &range.path,
            2,
            5,
            Severity::Error,
            "render/content-coverage",
            "Product Markdown omits RestockNotice",
        )
        .with_label(SourceLabel::new(
            range.clone(),
            "fn render_md() {\n    md_sync! {}\n}",
            "the notice is absent here",
            true,
        ))
        .with_label(SourceLabel::new(
            related,
            "notice.render(cx)",
            "rendered in HTML",
            false,
        ))
        .with_note("constructing a child does not render it")
        .with_suggestion(Suggestion {
            message: "acknowledge an intentional omission inside render_md".into(),
            range,
            replacement: "proa_macros::omit!(RestockNotice);".into(),
            applicability: SuggestionApplicability::MaybeIncorrect,
        });
        assert_eq!(diag.to_string(),"error[render/content-coverage]: Product Markdown omits RestockNotice\n --> src/product.md.rs:2:5\n  |\n1 | fn render_md() {\n2 |     md_sync! {}\n  |     ^^^^^^^^ the notice is absent here\n3 | }\n  |\n ::: src/product.html.rs:1:1\n  |\n1 | notice.render(cx)\n  | ------- rendered in HTML\n  |\n  = note: constructing a child does not render it\n  = help: acknowledge an intentional omission inside render_md\n          proa_macros::omit!(RestockNotice);\n");
    }
    #[test]
    fn rust_span_columns_are_unicode_scalar_offsets() {
        let expr: syn::Expr = syn::parse_str("(\"🦀\", value)").unwrap();
        let syn::Expr::Tuple(tuple) = expr else {
            panic!()
        };
        let range = SourceRange::from_span(
            Path::new("test.rs"),
            syn::spanned::Spanned::span(&tuple.elems[1]),
        );
        assert_eq!(range.column, 7);
        assert_eq!(range.end_column, 12);
    }
}

#[cfg(test)]
mod unicode_frame_tests {
    use super::*;
    #[test]
    fn source_underlines_use_display_width_after_wide_characters() {
        let r = SourceRange {
            path: "md.rs".into(),
            line: 1,
            column: 3,
            end_line: 1,
            end_column: 8,
        };
        let d = Diagnostic::new("md.rs", 1, 3, Severity::Info, "test/frame", "frame")
            .with_label(SourceLabel::new(r, "🦀 value", "value", true));
        assert!(d.to_string().contains("\n  |    ^^^^^ value"));
    }

    #[test]
    fn labels_keep_file_columns_and_clip_each_side_of_a_long_line() {
        let source = format!(
            "{}value{}\n{}",
            "界".repeat(200),
            "y".repeat(200),
            "z".repeat(500)
        );
        let range = SourceRange {
            path: "src/a.rs".into(),
            line: 1,
            column: 201,
            end_line: 1,
            end_column: 206,
        };
        let diagnostic =
            Diagnostic::new("src/a.rs", 1, 201, Severity::Error, "test/label", "label")
                .with_label(SourceLabel::new(range, &source, "starts here", true));
        let rendered = diagnostic.to_string();
        assert!(rendered.contains(" --> src/a.rs:1:201"));
        assert!(rendered.contains(&format!("\n  | {}^^^^^ starts here", " ".repeat(82))));
        assert!(!rendered.contains(&"界".repeat(60)));
        assert!(!rendered.contains(&"z".repeat(121)));
        assert_eq!(diagnostic.labels[0].source[1].text.len(), 500);
    }
}
