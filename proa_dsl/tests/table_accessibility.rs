// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_dsl::consolidate::{validate, validate_bounded};
use proa_dsl::parse_str;

fn hints(markup: &str) -> Vec<String> {
    let root = parse_str(markup).unwrap();
    let result = validate(&root);
    assert!(result.errors.is_empty(), "{markup}: {:?}", result.errors);
    result
        .warnings
        .into_iter()
        .filter(|w| w.title.starts_with("a11y/table-"))
        .map(|w| w.title)
        .collect()
}

#[test]
fn headers_are_case_sensitive_and_local_to_the_table() {
    for source in [
        r#"<table><tr><th id="price">"Price"</th></tr><tr><td headers="Price">"15"</td></tr></table>"#,
        r#"<table><tr><td id="price">"Price"</td><td headers="price">"15"</td></tr></table>"#,
        r#"<table><tr><td><span id="price">"Price"</span></td><td headers="price">"15"</td></tr></table>"#,
        r#"<table><tr><th id="price">"Price"</th></tr></table><table><tr><td headers="price">"15"</td></tr></table>"#,
        r#"<table><tr><td headers="price"><table><tr><th id="price">"Price"</th></tr></table></td></tr></table>"#,
        r#"<table><tr><th id="price">"Price"</th><td><table><tr><td headers="price">"15"</td></tr></table></td></tr></table>"#,
        r#"<table><tr><td headers="price">{value}</td></tr></table>"#,
        r#"<table><caption hidden>"Fares"</caption><tr><td headers="price">"15"</td></tr></table>"#,
        r#"<table><template aria-hidden="true"><th id="price">"Fare"</th></template><tr><td headers="price">"15"</td></tr></table>"#,
        r#"<table><tr><th id="price" headers="price">"Price"</th></tr></table>"#,
        r#"<table><tr><th id="price">"Price"</th><td headers="price price">"15"</td></tr></table>"#,
        r#"<table><tr><td headers="x" id="x">"15"</td></tr></table>"#,
        r#"<table><tr><th id="price">"Price"</th><td headers="price missing">"15"</td></tr></table>"#,
    ] {
        assert_eq!(hints(source), ["a11y/table-headers"], "{source}");
    }
}

#[test]
fn explicit_headers_need_unique_ids_across_the_authored_tree() {
    for duplicate in [
        r#"<td id="x">"Other"</td>"#,
        r#"<td><><span id="x">"Other"</span></></td>"#,
        r#"<td><span hidden ID="x">"Other"</span></td>"#,
        r#"<td><table><tr><th id="x">"Nested"</th></tr></table></td>"#,
    ] {
        let table = format!(
            r#"<table><tr>{duplicate}<th id="x">"Fare"</th><td headers="x">"15"</td></tr></table>"#
        );
        assert_eq!(hints(&table), ["a11y/table-headers"], "{duplicate}");
    }
    let table = r#"<table><tr><th id="x">"Fare"</th><td headers="x">"15"</td></tr></table>"#;
    for extra in [
        r#"<div id="x"></div>"#,
        r#"<table><tr><td id="x">"Other"</td></tr></table>"#,
        r#"<template id="x"></template>"#,
    ] {
        assert_eq!(hints(&format!("{extra}{table}")), ["a11y/table-headers"]);
        assert_eq!(hints(&format!("{table}{extra}")), ["a11y/table-headers"]);
    }
    for other in [
        r#"<div id="X"></div>"#,
        r#"<div id={name}></div>"#,
        r#"<template><div id="x"></div></template>"#,
        r#"<TEMPLATE><div id="x"></div></TEMPLATE>"#,
        r#"<textarea aria-label="Example"><span id="x"></span></textarea>"#,
        r#"<noscript><div id="x"></div></noscript>"#,
    ] {
        assert!(hints(&format!("{other}{table}")).is_empty(), "{other}");
    }
    let suppressed = r#"<table><tr><td id="x">"Other"</td><th id="x">"Fare"</th><td _a11y_ok headers="x">"15"</td></tr></table>"#;
    assert!(hints(suppressed).is_empty());
}

#[test]
fn an_unrelated_table_warning_cannot_hide_a_header_cycle() {
    let cycle = r#"<th id="a" headers="b">"Group"</th><th id="b" headers="a">"Fare"</th>"#;
    for extra in [
        r#"<th scope="column">"Zone"</th>"#,
        r#"<td scope>"15"</td>"#,
    ] {
        for row in [format!("{cycle}{extra}"), format!("{extra}{cycle}")] {
            let table = format!("<table><tr>{row}</tr></table>");
            assert_eq!(hints(&table), ["a11y/table-scope", "a11y/table-headers"]);
        }
    }
    let bad = r#"<td headers="missing">"15"</td>"#;
    for row in [format!("{cycle}{bad}"), format!("{bad}{cycle}")] {
        let table = format!("<table><tr>{row}</tr></table>");
        assert_eq!(hints(&table), ["a11y/table-headers"; 2]);
    }
    let opaque = format!("<table>{{other_rows}}<tr>{cycle}</tr></table>");
    assert_eq!(hints(&opaque), ["a11y/table-headers"]);

    let suppressed = r#"<table><tr><th id="a" _a11y_ok headers="b">"A"</th><th id="b" headers="a">"B"</th></tr></table>"#;
    assert!(hints(suppressed).is_empty());
}

#[test]
fn use_the_first_role_instead_of_comparing_the_whole_attribute() {
    for role in [
        "",
        "  ",
        "grid table",
        "table ",
        "\ttreegrid  grid",
        "table presentation",
    ] {
        let source = format!(
            r#"<table role="{role}"><tr><th scope="column">"Fare"</th><td headers="missing">"15"</td></tr></table>"#
        );
        assert_eq!(
            hints(&source),
            ["a11y/table-scope", "a11y/table-headers"],
            "{source}"
        );
    }
    for source in [
        r#"<table role="presentation table"><tr><td headers="missing">"15"</td></tr></table>"#,
        r#"<table role={mode}><tr><td headers="missing">"15"</td></tr></table>"#,
        r#"<table><tr><td id="fare" role="rowheader cell">"Fare"</td><td headers="fare">"15"</td></tr></table>"#,
        r#"<table><tr><td id="fare" _a11y_ok role="doc-example columnheader">"Fare"</td><td headers="fare">"15"</td></tr></table>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    assert_eq!(
        hints(
            r#"<table><tr><td id="fare" role="cell rowheader">"Fare"</td><td headers="fare">"15"</td></tr></table>"#
        ),
        ["a11y/table-headers"]
    );
}

#[test]
fn table_hints_follow_the_first_recognized_table_role() {
    // Exercise the source-hint pass independently of role validation.
    for (role, expected) in [
        ("future-role grid", true),
        ("future-role presentation table", false),
        ("GRID TABLE", true),
        ("doc-chapter table", false),
    ] {
        let source =
            format!(r#"<table role="{role}"><tr><td headers="missing">"15"</td></tr></table>"#);
        let mut found = false;
        let _ =
            proa_dsl::consolidate::accessibility::visit(&parse_str(&source).unwrap(), |finding| {
                found |= finding.code == "a11y/table-headers";
                std::ops::ControlFlow::Continue(())
            });
        assert_eq!(found, expected, "{role}");
    }
}

#[test]
fn valid_relationships_can_span_groups_and_refer_forward_or_across_fragments() {
    for source in [
        r#"<table><tr><td headers="row col">"15"</td><th id="row" scope="ROW">"June"</th><th id="col">"Price"</th></tr></table>"#,
        r#"<table><><thead><tr><><th id="cost">"Cost"</th></></tr></thead></><tbody><><tr><td headers="  cost\t ">{price}</td></tr></></tbody></table>"#,
        r#"<table><thead><tr><th colspan="2" id="fees">"Fees"</th></tr><tr><th headers="fees" id="a">"One"</th><th headers="fees" id="b">"Two"</th></tr></thead><tr><td colspan="2" headers="a b">"15"</td></tr></table>"#,
        r#"<table><tr><th id="x" _a11y_ok>"Price"</th><td headers="x">"15"</td></tr></table>"#,
        r#"<table><tr><td role="columnheader" id="x">"Price"</td><td headers="x">"15"</td></tr></table>"#,
        r#"<table><tr><th id="x">"Price"</th><td headers="x"><table><tr><th id="y">"Fee"</th><td headers="y">"3"</td></tr></table></td></tr></table>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
}

#[test]
fn dynamic_structure_does_not_hide_definite_local_mistakes() {
    for source in [
        r#"<table>{head}<tr><td headers="price">"15"</td></tr></table>"#,
        r#"<table><tbody>{header_rows}<tr><td headers="price">"15"</td></tr></tbody></table>"#,
        r#"<table><tr>{head}<td headers="price">"15"</td></tr></table>"#,
        r#"<table><tr><th id={id}>"Price"</th><td headers="price">"15"</td></tr></table>"#,
        r#"<table><tr><td headers={names}>"15"</td></tr></table>"#,
        r#"<table role="presentation"><tr><td headers="missing">"15"</td></tr></table>"#,
        r#"<table hidden><tr><td headers="x">"15"</td></tr></table>"#,
        r#"<table><tbody aria-hidden="true"><tr><td headers="x">"15"</td></tr></tbody></table>"#,
        r#"<table><tr><td _a11y_ok headers="x">"15"</td></tr></table>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    assert_eq!(
        hints(r#"<table>{head}<tr><td id="self" headers="self">"15"</td></tr></table>"#),
        ["a11y/table-headers"]
    );
    assert_eq!(
        hints(r#"<table _a11y_ok><tr><td headers="x">"15"</td></tr></table>"#),
        ["a11y/table-headers"]
    );
}

#[test]
fn scope_belongs_on_headers_and_accepts_the_four_html_keywords() {
    for value in ["col", "RoW", "rowgroup", "colgroup"] {
        let source = format!(
            r#"<table><colgroup><col /></colgroup><tbody><tr><th scope="{value}">"Name"</th></tr></tbody></table>"#
        );
        assert!(hints(&source).is_empty(), "{source}");
    }
    for source in [
        r#"<table><tr><th scope="column">"Name"</th></tr></table>"#,
        r#"<table><tr><td scope="col">"Name"</td></tr></table>"#,
        r#"<table><tr><th scope>"Name"</th></tr></table>"#,
    ] {
        assert_eq!(hints(source), ["a11y/table-scope"], "{source}");
    }
    assert!(hints(r#"<table><tr><th scope={scope}>"Name"</th></tr></table>"#).is_empty());
}

#[test]
fn simple_columns_consider_explicit_headers_and_all_data_rows() {
    let table = |rows: &str| {
        format!(
            r#"<table><thead><tr><th id="city">"City"</th><th id="count" scope="col">"Count"</th></tr></thead><tbody>{rows}</tbody></table>"#
        )
    };
    for rows in [
        r#"<tr><td>"Paris"</td></tr>"#,
        r#"<tr><td>"Paris"</td><td headers="city">"4"</td></tr>"#,
    ] {
        assert_eq!(hints(&table(rows)), ["a11y/table-column"], "{rows}");
    }
    for rows in [
        "",
        r#"<tr><td>"Paris"</td><td>"4"</td></tr>"#,
        r#"<tr><td>"Paris"</td></tr><tr><td headers="count">"4"</td></tr>"#,
        r#"<tr><td>"Paris"</td></tr><tr><td colspan="2">"Total"</td></tr>"#,
        r#"<tr><td rowspan={n}>"Paris"</td></tr>"#,
        r#"<tr><td headers={values}>"4"</td></tr>"#,
        r#"<tr><td>"Paris"</td></tr>{other_rows}"#,
        r#"<tr><th scope="row">"Paris"</th><td>"4"</td></tr>"#,
    ] {
        assert!(hints(&table(rows)).is_empty(), "{rows}");
    }
}

#[test]
fn table_checks_share_the_diagnostic_limit() {
    let root =
        parse_str(r#"<table><tr><td headers="x">"A"</td><td headers="y">"B"</td></tr></table>"#)
            .unwrap();
    let result = validate_bounded(&root, 1);
    assert!(result.limit_reached);
    assert_eq!(result.validation.warnings.len(), 1);
    assert_eq!(result.validation.warnings[0].title, "a11y/table-headers");
}

#[test]
fn an_opt_out_never_moves_the_same_problem_to_another_cell() {
    for source in [
        r#"<table><tr><th>"Price"</th></tr><tr><td _a11y_ok headers="x">"15"</td></tr></table>"#,
        r#"<table><tr><th>"City"</th><th _a11y_ok>"Count"</th></tr><tr><td>"Paris"</td></tr></table>"#,
    ] {
        assert!(hints(source).is_empty(), "{source}");
    }
    let duplicate = r#"<table><tr><th id="x">"A"</th><th id="x">"B"</th></tr><tr><td headers="x">"15"</td></tr></table>"#;
    assert_eq!(hints(duplicate), ["a11y/table-headers"]);
}

#[test]
fn overlapping_cycles_warn_at_most_once_at_each_source_value() {
    let root = parse_str(
        r#"<table><tr>
        <th id="a" headers="b c">"A"</th>
        <th id="b" headers="a c">"B"</th>
        <th id="c" headers="a b">"C"</th>
    </tr></table>"#,
    )
    .unwrap();
    let result = validate(&root);
    let lines: Vec<_> = result
        .warnings
        .iter()
        .filter(|w| w.title == "a11y/table-headers")
        .map(|w| w.span.start().line)
        .collect();
    assert_eq!(lines, [3, 4]);
}

#[test]
fn header_relationships_must_not_cycle() {
    let cycle = r#"<table>
        <tr>
            <th id="a" headers="b">"Group"</th>
            <th id="b" headers="c">"Category"</th>
            <th id="c" headers="a">"Item"</th>
        </tr>
    </table>"#;
    assert_eq!(hints(cycle), ["a11y/table-headers"]);
    let shared = r#"<table>
        <tr>
            <th id="a" headers="b c">"Group"</th>
            <th id="b" headers="d">"Category"</th>
            <th id="c" headers="d">"Item"</th>
            <th id="d">"Shared"</th>
        </tr>
    </table>"#;
    assert!(hints(shared).is_empty());
}

#[test]
fn large_flat_header_chains_do_not_require_deep_recursion() {
    use std::fmt::Write;
    let mut source = String::from("<table><tr>");
    for i in 0..2048 {
        write!(
            source,
            r#"<th id="h{i}" headers="h{}">"Column"</th>"#,
            i + 1
        )
        .unwrap();
    }
    source.push_str(r#"<th id="h2048" headers="h0">"Last"</th></tr></table>"#);
    assert_eq!(hints(&source), ["a11y/table-headers"]);
}

#[test]
fn column_group_scope_needs_a_possible_column_group() {
    for group in [
        r#"<colgroup span="2"></colgroup>"#,
        "<colgroup><col /></colgroup>",
        "{columns}",
    ] {
        let table = format!(r#"<table>{group}<tr><th scope="colgroup">"Prices"</th></tr></table>"#);
        assert!(hints(&table).is_empty(), "{table}");
    }
    assert_eq!(
        hints(r#"<table><tr><th scope="colgroup">"Prices"</th></tr></table>"#),
        ["a11y/table-scope"]
    );
    assert_eq!(
        hints(r#"<TABLE><TR><TD HEADERS="x">"Price"</TD></TR></TABLE>"#),
        ["a11y/table-headers"]
    );
}
