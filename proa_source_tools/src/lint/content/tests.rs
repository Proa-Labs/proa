// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use super::*;

const IMPORTS:&str = "use proa_core::{WebRenderSync, WebRender, WebRenderSend, MdRenderSync, MdRender, to_async, to_md_async, text}; use proa_macros::{html_sync, html, md_sync, md, omit};";
fn fixture(html: &str, markdown: &str) -> String {
    format!("{IMPORTS}\nstruct Product {{title: String, data: Data, stock:u32, items: Vec<Data>, image: String}}\nstruct Data; struct RestockNotice; struct Impact;\nimpl WebRenderSync for Product {{fn render(self, cx: &mut Cx)->Result {{ {html} }} }}\nimpl MdRenderSync for Product {{fn render_md(self, cx: &mut Cx)->Result {{ {markdown} }} }}")
}
fn lint(source: &str) -> Vec<Diagnostic> {
    let path = PathBuf::from("/coverage/src/lib.rs");
    lint_sources(
        &[(path.clone(), source.into())],
        &BTreeSet::from([path]),
        false,
        &ContentOptions::default(),
    )
}
fn code(diags: &[Diagnostic], code: &str) -> usize {
    diags.iter().filter(|d| d.code == code).count()
}
fn missing(source: &str) -> Vec<Diagnostic> {
    lint(source)
        .into_iter()
        .filter(|d| d.code == "render/content-coverage")
        .collect()
}

#[test]
fn deletion_catches_child_even_when_inputs_are_equal() {
    let original = fixture(
        "html_sync! { {RestockNotice::new(self.data)} {Impact::new(self.data)} }.render(cx)",
        r####"let restock=RestockNotice::new(self.data); let impact=Impact::new(self.data); md_sync! { r###"{restock} {impact}"### }.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&original), "render/content-coverage"), 0);
    let mutated = original.replace("{restock} {impact}", "{restock}");
    let diags = missing(&mutated);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].severity, Severity::Error);
    assert!(diags[0].message.contains("Impact"));
    assert!(diags[0].help.as_ref().unwrap().contains("{impact}"));
    assert_eq!(diags[0].labels.len(), 2);
}

#[test]
fn send_templates_preserve_html_content_checks() {
    let source = fixture(
        "proa::html_send! {{self.title}}.render_send(cx)",
        r#"md_sync! {"{self.title}"}.render_md(cx)"#,
    )
    .replace(
        "impl WebRenderSync for Product",
        "impl WebRenderSend for Product",
    )
    .replace("fn render(self", "fn render_send(self");
    assert!(lint(&source).is_empty());
    let missing_title = source.replace(r#"md_sync! {"{self.title}"}"#, r#"md_sync! {""}"#);
    assert_eq!(missing(&missing_title).len(), 1);
}

#[test]
fn markdown_scopes_do_not_hide_missing_content() {
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r#"md_sync! {"{self.title}"}.render_md(cx)?; cx.md_blank_line()?; Ok(())"#,
    )
    .replace("&mut Cx", "&mut proa_core::WebContext");
    assert!(lint(&src).is_empty());
    let missing_title = src.replace("md_sync! {\"{self.title}\"}", "md_sync! {\"\"}");
    assert_eq!(missing(&missing_title).len(), 1);
}

#[test]
fn markdown_code_content_is_a_render_capability_not_a_cfg_variant() {
    let source = r#"
use proa_core::{WebRenderSync, MdRenderSync, MdCodeContent};
use proa_macros::{html_sync, md_sync};
struct Badge<C> { children: C }
impl<C: WebRenderSync> WebRenderSync for Badge<C> {
    fn render(self, cx: &mut Cx) -> Result { html_sync! {{self.children}}.render(cx) }
}
impl<C: MdCodeContent> MdRenderSync for Badge<C> {
    fn render_md(self, cx: &mut Cx) -> Result { md_sync! {"{self.children}"}.render_md(cx) }
}
"#;
    assert!(lint(source).is_empty());
    let changed = source.replace("md_sync! {\"{self.children}\"}", "md_sync! {\"\"}");
    assert_eq!(missing(&changed).len(), 1);
}
#[test]
fn unused_template_and_uncalled_closure_never_count() {
    for extra in [
        r####"let unused=md_sync! {r###"{self.title}"###};"####,
        r####"let closure=|| md_sync! {r###"{self.title}"###};"####,
    ] {
        let src = fixture(
            "html_sync! {{self.title}}.render(cx)",
            &format!(r####"{extra} md_sync! {{r###""###}}.render_md(cx)"####),
        );
        assert_eq!(missing(&src).len(), 1);
    }
}
#[test]
fn alias_uses_definition_time_binding_with_shadowing() {
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"let x=self.title;let alias=x;let x=self.image;md_sync! {r###"{alias}"###}.render_md(cx)"####,
    );
    assert!(missing(&src).is_empty());
    let bad = src.replace("{alias}", "{x}");
    assert_eq!(missing(&bad).len(), 1);
}
#[test]
fn conditions_do_not_count_as_output_and_wrong_guard_is_unchecked() {
    let src=fixture("html_sync! { {if self.stock == 0 {html_sync! {{RestockNotice::new(self.data)}}}} }.render(cx)",r####"md_sync! { r###"{if self.stock > 0 {{RestockNotice::new(self.data)}}}"###}.render_md(cx)"####);
    let diags = lint(&src);
    assert_eq!(code(&diags, "render/content-coverage-unchecked"), 1);
    assert_eq!(code(&diags, "render/content-coverage"), 0);
    assert_eq!(diags[0].severity, Severity::Warning);
    assert!(diags[0]
        .notes
        .iter()
        .any(|n| n.contains("same input states")));
    let tested = fixture(
        "html_sync! {{self.stock}}.render(cx)",
        r####"if self.stock>0 {} md_sync! {r###""###}.render_md(cx)"####,
    );
    assert_eq!(missing(&tested).len(), 1);
}
#[test]
fn rendered_helpers_cover_their_inputs_without_asserting_equivalent_output() {
    let src = fixture(
        "html_sync! {{RestockNotice::new(self.data)}}.render(cx)",
        "summary(self.data).render_md(cx)",
    );
    assert!(lint(&src).is_empty(), "{:?}", lint(&src));
    let changed = src.replace("summary(self.data)", "summary(self.image)");
    assert_eq!(missing(&changed).len(), 1);
    let multiple = fixture(
        "html_sync! {{RestockNotice::new(self.data, self.stock)}}.render(cx)",
        "summary(self.data, self.stock).render_md(cx)",
    );
    assert!(lint(&multiple).is_empty(), "{:?}", lint(&multiple));
    assert_eq!(
        missing(&multiple.replace(
            "summary(self.data, self.stock)",
            "summary(self.data, self.image)"
        ))
        .len(),
        1
    );
}

#[test]
fn unresolved_render_trait_discovery_is_a_warning() {
    let source = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###"{self.title}"###}.render_md(cx)"####,
    )
    .replace(
        IMPORTS,
        "use proa_core::*; use proa_macros::{html_sync, md_sync};",
    );
    let diags = lint(&source);
    assert!(!diags.is_empty());
    assert!(diags.iter().all(|d| {
        d.code == "render/content-coverage-unchecked" && d.severity == Severity::Warning
    }));
}
#[test]
fn context_and_loader_preparation_do_not_create_content_obligations() {
    for preparation in [
        "let loader = cx.loader(); let unused = loader.load(query).await?;",
        "let unused = cx.load_typed::<Data>(query).await?;",
        "let mode = cx.render_mode(); cx.set_render_mode(mode);",
        "let request = cx.request(); let headers = request.headers(); let _ = headers;",
        "let request = cx.request_mut(); let headers = request.headers_mut(); headers.insert(name, value);",
        "cx.head_mut().add_asset(asset); cx.telemetry_mut().record(event);",
        "let locals = cx.locals_mut(); locals.insert(42u32);",
        "let output = &mut *cx; let unused = output.load_bytes(query).await?;",
    ] {
        let src = fixture(
            "html_sync! {{self.title}}.render(cx)",
            &format!(r####"{preparation} md_sync! {{r###"{{self.title}}"###}}.render_md(cx)"####),
        )
        .replace("&mut Cx", "&mut proa_core::WebContext");
        assert!(lint(&src).is_empty(), "{preparation}: {:?}", lint(&src));
    }
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"let unused = cx.load_typed::<Data>(query).await?; md_sync! {r###""###}.render_md(cx)"####,
    )
    .replace("&mut Cx", "&mut RenderCx");
    let src = format!("use proa_core::WebContext as RenderCx; {src}");
    assert_eq!(
        missing(&src).len(),
        1,
        "unused loader data cannot cover a field"
    );
    assert_eq!(code(&lint(&src), "render/content-coverage-unchecked"), 0);
}
#[test]
fn rendered_loader_inputs_match_without_markers_and_context_output_is_informational() {
    let src = fixture(
        "let stock = cx.load_typed::<Data>(self.stock).await?; html_sync! {{badge(stock)}}.render(cx)",
        r####"let stock = cx.load_typed::<Data>(self.stock).await?; md_sync! {r###"{summary(stock)}"###}.render_md(cx)"####,
    ).replace("&mut Cx", "&mut proa_core::WebContext");
    assert!(lint(&src).is_empty(), "{:?}", lint(&src));
    for output in [
        r####"let stock = cx.load_typed::<Data>(query).await?; md_sync! {r###"{stock}"###}.render_md(cx)"####,
        r####"let response = cx.response(); md_sync! {r###"{response}"###}.render_md(cx)"####,
    ] {
        let src = fixture("html_sync! {{self.title}}.render(cx)", output)
            .replace("&mut Cx", "&mut proa_core::WebContext");
        assert_eq!(
            code(&lint(&src), "render/content-coverage-unchecked"),
            1,
            "{output}"
        );
        assert!(missing(&src).is_empty());
    }
}
#[test]
fn infrastructure_exemptions_preserve_actual_and_opaque_output() {
    for preparation in [
        "cx.write_md_text(value)?;",
        "cx.output_mut().write(value)?;",
        "write_summary(self.data, cx)?;",
        "cx.set_csp_nonce({ write_summary(self.data, cx)?; None });",
        "cx.locals_mut().insert(|| write_summary(self.data, cx));",
        "cx.response_mut().custom_write(cx);",
        "let loader = cx.loader().clone(); loader.load({ write_summary(self.data, cx)?; query }).await?;",
    ] {
        let src = fixture(
            "html_sync! {{self.title}}.render(cx)",
            &format!(r####"{preparation} md_sync! {{r###""###}}.render_md(cx)"####),
        )
        .replace("&mut Cx", "&mut proa_core::WebContext");
        assert_eq!(
            code(&lint(&src), "render/content-coverage-unchecked"),
            1,
            "{preparation}"
        );
        assert!(missing(&src).is_empty(), "{preparation}");
    }
}
#[test]
fn borrowed_loader_arguments_preserve_opaque_output_writes() {
    let source = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"let loader = cx.loader().clone(); let _unused = loader.load(&{ write_summary(self.title, cx)?; request }).await?; md_sync! {r###""###}.render_md(cx)"####,
    )
    .replace("&mut Cx", "&mut proa_core::WebContext");
    let diagnostics = lint(&source);
    assert_eq!(code(&diagnostics, "render/content-coverage-unchecked"), 1);
    assert_eq!(code(&diagnostics, "render/content-coverage"), 0);
}
#[test]
fn borrowed_callbacks_remain_unchecked_instead_of_confirmed_missing() {
    for call in [
        "invoke(&mut || write_summary(self.title, cx))",
        "handler.invoke(&mut || write_summary(self.title, cx))",
        "let mut callback = || write_summary(self.title, cx); invoke(&mut callback)",
        "let mut callback = || write_summary(self.title, cx); callback()",
    ] {
        let source = fixture("html_sync! {{self.title}}.render(cx)", call)
            .replace("&mut Cx", "&mut proa_core::WebContext");
        let diagnostics = lint(&source);
        assert_eq!(
            code(&diagnostics, "render/content-coverage-unchecked"),
            1,
            "{call}"
        );
        assert_eq!(code(&diagnostics, "render/content-coverage"), 0, "{call}");
    }
}
#[test]
fn familiar_method_names_do_not_exempt_custom_or_shadowed_contexts() {
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"cx.load_json(query); md_sync! {r###""###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&src), "render/content-coverage-unchecked"), 1);
    let local = format!("mod proa_core {{ pub struct WebContext; }} {src}")
        .replace("impl WebRenderSync", "impl ::proa_core::WebRenderSync")
        .replace("impl MdRenderSync", "impl ::proa_core::MdRenderSync")
        .replace("&mut Cx", "&mut proa_core::WebContext");
    assert_eq!(
        code(&lint(&local), "render/content-coverage-unchecked"),
        1,
        "{:?}",
        lint(&local)
    );
    let shadowed = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"let cx = custom_context(); cx.load_json(query); md_sync! {r###""###}.render_md(cx)"####,
    )
    .replace("&mut Cx", "&mut proa_core::WebContext");
    assert_eq!(
        code(&lint(&shadowed), "render/content-coverage-unchecked"),
        1
    );
    let reassigned = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"let mut locals = cx.locals_mut(); locals = custom_storage(); locals.insert(value); md_sync! {r###""###}.render_md(cx)"####,
    ).replace("&mut Cx", "&mut proa_core::WebContext");
    assert_eq!(
        code(&lint(&reassigned), "render/content-coverage-unchecked"),
        1
    );
}
#[test]
fn line_omissions_are_precise_and_checked_for_rot() {
    let source = "html_sync! {{RestockNotice::new(self.data)} {Impact::new(self.data)}}.render(cx)";
    let target =
        r####"omit!(RestockNotice); md_sync! {r###"{Impact::new(self.data)}"###}.render_md(cx)"####;
    assert!(lint(&fixture(source, target)).is_empty());
    let ambiguous = fixture(
        source,
        r####"omit!(self.data);md_sync! {r###""###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&ambiguous), "render/content-omit-ambiguous"), 1);
    assert_eq!(missing(&ambiguous).len(), 2);
    let stale = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"omit!(self.image);md_sync! {r###"{self.title}"###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&stale), "render/content-omit-stale"), 1);
    let redundant = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"omit!(self.title);md_sync! {r###"{self.title}"###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&redundant), "render/content-omit-redundant"), 1);
}
#[test]
fn local_and_literal_omissions_allow_intentional_differences() {
    let src = fixture(
        "html_sync! {{RestockNotice::new(self.data)}}.render(cx)",
        r####"let notice=RestockNotice::new(self.data);omit!(&notice, "Web only", from="html");md_sync! {r###""###}.render_md(cx)"####,
    );
    assert!(lint(&src).is_empty());
    let src = fixture(
        "html_sync! { \"Available\" }.render(cx)",
        r####"omit!("Available");md_sync! {r###""###}.render_md(cx)"####,
    );
    assert!(lint(&src).is_empty());
}
#[test]
fn helper_inputs_and_static_copy_are_inferred() {
    let src = fixture(
        "html_sync! {{badge(self.stock)}}.render(cx)",
        r####"md_sync! {r###"{status_text(self.stock)}"###}.render_md(cx)"####,
    );
    assert!(lint(&src).is_empty());
    let src = fixture(
        "html_sync! {{text(\"Available soon\")}}.render(cx)",
        r####"md_sync! {r###""###}.render_md(cx)"####,
    );
    assert_eq!(missing(&src).len(), 1);
}
#[test]
fn ordinary_static_copy_does_not_hide_a_missing_dynamic_child() {
    let src = fixture(
        "html_sync! { \"Notice\" {RestockNotice::new(self.data)}}.render(cx)",
        r####"md_sync! {r###"# Product"###}.render_md(cx)"####,
    );
    assert_eq!(missing(&src).len(), 2);
    let static_only = fixture(
        "html_sync! {\"Available\"}.render(cx)",
        r####"md_sync! {r###""###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&static_only), "render/content-coverage"), 1);
}
#[test]
fn semantic_attributes_count_styling_does_not() {
    let src = fixture(
        "html_sync! {<img class={self.title} alt={self.image} />}.render(cx)",
        r####"md_sync! {r###"{self.image}"###}.render_md(cx)"####,
    );
    assert!(lint(&src).is_empty());
    let omitted = src.replace("{self.image}\"###", "\"###");
    assert_eq!(missing(&omitted).len(), 1);
}
#[test]
fn adapter_and_actual_sink_initializer_are_supported() {
    let src = fixture(
        "let output=html_sync! {{text(self.title)}};let result=output.render(cx);result",
        r####"let output=md_sync! {r###"{text(self.title)}"###};let result=output.render_md(cx);result"####,
    );
    assert!(lint(&src).is_empty());
    let src = fixture(
        "html! {{to_async(RestockNotice::new(self.data))}}.render(cx)",
        r####"md! {r###"{to_md_async(RestockNotice::new(self.data))}"###}.render_md(cx)"####,
    );
    assert!(lint(&src).is_empty());
}
#[test]
fn taking_or_borrowing_a_collection_keeps_the_same_item_coverage() {
    let html = r#"html_sync! { <ul>{for item in self.items {
        html_sync! { <li>{item.title}</li> }
    }}</ul> }.render(cx)"#;
    for md in [
        r##"md_sync! { r#"{for item in &self.items {
            md_sync! { "- {item.title}\n" }
        }}"# }.render_md(cx)"##,
        r#"for item in &self.items { md_sync! { "- {item.title}\n" }.render_md(cx)?; } Ok(())"#,
    ] {
        let result = lint(&fixture(html, md));
        assert!(result.is_empty(), "{md}: {result:#?}");
        let missing = lint(&fixture(html, &md.replace("{item.title}", "placeholder")));
        assert_eq!(code(&missing, "render/content-coverage"), 1, "{missing:#?}");
    }
    let conditional = r#"if self.stock > 0 {
        for item in &self.items { md_sync! { "- {item.title}\n" }.render_md(cx)?; }
    } Ok(())"#;
    let result = lint(&fixture(html, conditional));
    assert_eq!(
        code(&result, "render/content-coverage-unchecked"),
        1,
        "{result:#?}"
    );
}

#[test]
fn loop_elements_are_not_a_collection_length() {
    let src = fixture(
        "html_sync! {{for item in self.items {html_sync! {{item}}}}}.render(cx)",
        r####"md_sync! {r###"{for item in self.items {{item}}}"###}.render_md(cx)"####,
    );
    assert!(lint(&src).is_empty());
    let bad = src.replace(
        "{for item in self.items {{item}}}\"###",
        "{self.items.len()}\"###",
    );
    assert_eq!(missing(&bad).len(), 1);
}
#[test]
fn whole_view_skip_on_impl_or_method_and_single_target_are_valid() {
    for attr in [
        "#[proa_macros::content(skip)] impl MdRenderSync",
        "impl MdRenderSync",
    ] {
        let mut src = fixture(
            "html_sync! {{self.title}}.render(cx)",
            r####"md_sync! {r###""###}.render_md(cx)"####,
        );
        src = src.replace("impl MdRenderSync", attr);
        if attr == "impl MdRenderSync" {
            src = src.replace("fn render_md", "#[proa_macros::content(skip)] fn render_md");
        }
        assert!(lint(&src).is_empty());
    }
    let src = format!(
        r####"{IMPORTS} struct OnlyMd;impl MdRenderSync for OnlyMd {{fn render_md(self,cx:&mut Cx)->Result {{md_sync! {{r###""###}}.render_md(cx)}}}}"####
    );
    assert!(lint(&src).is_empty());
    let html = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###""###}.render_md(cx)"####,
    );
    let html = html.split("impl MdRenderSync").next().unwrap();
    assert!(lint(html).is_empty());
}
#[test]
fn removed_counterpart_requirement_is_rejected_as_an_unknown_option() {
    let source = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###"{self.title}"###}.render_md(cx)"####,
    )
    .replace(
        "impl WebRenderSync",
        "#[proa_macros::content(require=\"markdown\")] impl WebRenderSync",
    );
    let diagnostics = lint(&source);
    assert_eq!(code(&diagnostics, "render/content-policy-invalid"), 1);
    assert!(diagnostics[0]
        .message
        .contains("expected `skip`, `reason`, `source`, or `from`"));
}
#[test]
fn registered_future_target_reuses_coverage_and_omissions() {
    let mut options = ContentOptions::default();
    let mut target = options.targets[1].clone();
    target.name = "text".into();
    target.display_name = "Text".into();
    target.traits = vec!["my_render::TextRender".into()];
    target.methods = vec!["render_text".into()];
    target.templates = vec!["my_render::plain".into()];
    options.targets.push(target);
    options.comparisons.push(("html".into(), "text".into()));
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###"{self.title}"###}.render_md(cx)"####,
    );
    let src=format!("{src}\nimpl my_render::TextRender for Product {{fn render_text(self,cx:&mut Cx)->Result {{my_render::plain! {{r###\"\"###}}.render_text(cx)}}}}");
    // External qualified registrations must not need suffix guessing.
    let path = PathBuf::from("/coverage/src/lib.rs");
    let diags = lint_sources(
        &[(path.clone(), src)],
        &BTreeSet::from([path]),
        false,
        &options,
    );
    assert_eq!(code(&diags, "render/content-coverage"), 1);
    assert!(diags[0].message.contains("Text"));
}

#[test]
fn child_local_does_not_waive_another_child_sharing_data() {
    let src = fixture(
        "html_sync! {{RestockNotice::new(self.data)} {Impact::new(self.data)}}.render(cx)",
        r####"let notice=RestockNotice::new(self.data);omit!(&notice);md_sync! {r###""###}.render_md(cx)"####,
    );
    let diags = missing(&src);
    assert_eq!(diags.len(), 1);
    assert!(diags[0].message.contains("Impact"));
    assert_eq!(code(&lint(&src), "render/content-omit-ambiguous"), 0);
}
#[test]
fn raw_literals_named_args_and_unicode_keep_authored_ranges() {
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###"
    🦀 {self.title}
    "###}.render_md(cx)"####,
    );
    let source = src.replace("{self.title}\n", "{self.image}\n");
    let diags = missing(&source);
    assert_eq!(diags.len(), 1);
    let label = &diags[0].labels[1];
    assert!(label.source.iter().any(|l| l.text.contains("self.title")));
    let guards = fixture(
        "html_sync! {{if self.stock==0 {html_sync! {{self.title}}}}}.render(cx)",
        r####"md_sync! {r###"
    🦀 {if self.stock>0 {{self.title}}}
    "###}.render_md(cx)"####,
    );
    let diags = lint(&guards);
    let primary = &diags
        .iter()
        .find(|d| d.code == "render/content-coverage-unchecked")
        .unwrap()
        .labels[0];
    let text = guards.lines().nth(primary.range.line - 1).unwrap();
    assert_eq!(
        text.chars()
            .skip(primary.range.column - 1)
            .take(primary.range.end_column - primary.range.column)
            .collect::<String>(),
        "self.stock>0"
    );
    let named = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###"{title}"###,title=self.title}.render_md(cx)"####,
    );
    assert!(lint(&named).is_empty());
}
#[test]
fn code_literal_braces_are_never_dynamic_coverage() {
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###"`{self.title}`"###}.render_md(cx)"####,
    );
    assert_eq!(missing(&src).len(), 1);
}

#[test]
fn markdown_named_arguments_follow_the_same_scopes_as_rust_locals() {
    let shadowed = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {"{ { let title = self.image; title } }", title = self.title}.render_md(cx)"####,
    );
    assert_eq!(
        missing(&shadowed).len(),
        1,
        "a shadowed argument contributes no output"
    );

    let nested = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###"{if true { md_sync! { "{title}" } }}"###, title = self.title}.render_md(cx)"####,
    );
    assert!(
        missing(&nested).is_empty(),
        "nested templates see the surrounding binding"
    );

    let simultaneous = fixture(
        "html_sync! {{self.title}{self.image}}.render(cx)",
        r####"let title = self.image; md_sync! {"{title}{image}", title = self.title, image = title}.render_md(cx)"####,
    );
    assert!(
        missing(&simultaneous).is_empty(),
        "all argument initializers use the caller's scope"
    );
}
#[test]
fn registered_traits_resolve_aliases_not_similar_suffixes() {
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###""###}.render_md(cx)"####,
    )
    .replace(
        "use proa_core::{",
        "use proa_core::MdRenderSync as Markdown; use proa_core::{",
    )
    .replace("impl MdRenderSync", "impl Markdown");
    assert_eq!(missing(&src).len(), 1);
    let false_trait = src.replace("impl Markdown", "impl OtherMdRenderSync");
    assert!(lint(&false_trait).is_empty());
}
fn multi(files: &[(&str, &str)], selected: &[&str]) -> Vec<Diagnostic> {
    let sources = files
        .iter()
        .map(|(p, s)| (PathBuf::from(format!("/fixture/{p}")), s.to_string()))
        .collect::<Vec<_>>();
    let reporting = selected
        .iter()
        .map(|p| PathBuf::from(format!("/fixture/{p}")))
        .collect();
    lint_sources(&sources, &reporting, false, &ContentOptions::default())
}
#[test]
fn changed_file_pairs_unchanged_counterpart_and_modules_do_not_collide() {
    let root = "mod product;mod html;mod markdown;mod unrelated;";
    let product = "pub struct Product;";
    let html=format!("{IMPORTS} use crate::product::Product;impl WebRenderSync for Product {{fn render(self,cx:&mut Cx)->Result{{html_sync! {{{{text(\"available\")}}}}.render(cx)}}}}");
    let md = format!(
        r####"{IMPORTS} use crate::product::Product;impl MdRenderSync for Product {{fn render_md(self,cx:&mut Cx)->Result{{md_sync! {{r###""###}}.render_md(cx)}}}}"####
    );
    let unrelated = format!(
        r####"{IMPORTS} struct Product;impl MdRenderSync for Product {{fn render_md(self,cx:&mut Cx)->Result{{md_sync! {{r###""###}}.render_md(cx)}}}}"####
    );
    let files = [
        ("src/lib.rs", root),
        ("src/product.rs", product),
        ("src/html.rs", html.as_str()),
        ("src/markdown.rs", md.as_str()),
        ("src/unrelated.rs", unrelated.as_str()),
    ];
    let diags = multi(&files, &["src/markdown.rs"]);
    assert_eq!(code(&diags, "render/content-coverage"), 1);
    assert_eq!(
        diags[0].labels[1].range.path,
        PathBuf::from("/fixture/src/html.rs")
    );
    assert_eq!(
        code(&multi(&files, &["src/html.rs"]), "render/content-coverage"),
        1
    );
    assert!(multi(&files, &["src/unrelated.rs"]).is_empty());
}
#[test]
fn explicit_separate_types_compare_shared_literals() {
    let src = format!(
        r####"{IMPORTS} struct HtmlProduct;struct MdProduct;impl WebRenderSync for HtmlProduct {{fn render(self,cx:&mut Cx)->Result{{html_sync! {{{{text("Available")}}}}.render(cx)}}}} #[proa_macros::content(source=HtmlProduct,from="html")] impl MdRenderSync for MdProduct {{fn render_md(self,cx:&mut Cx)->Result{{md_sync! {{r###"{{text("Available")}}"###}}.render_md(cx)}}}}"####
    );
    assert_eq!(code(&lint(&src), "render/content-coverage"), 0);
    assert_eq!(code(&lint(&src), "render/content-coverage-unchecked"), 0);
    let bad = src.replace("{text(\"Available\")}\"###", "\"###");
    assert_eq!(missing(&bad).len(), 1);
}
#[test]
fn configuration_and_generic_identity_do_not_guess() {
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###"{self.title}"###}.render_md(cx)"####,
    )
    .replace(
        "impl MdRenderSync",
        "#[cfg(feature=\"md\")] impl MdRenderSync",
    );
    assert_eq!(code(&lint(&src), "render/content-coverage-unchecked"), 1);
    let generic = format!(
        r####"{IMPORTS} struct Product<T> {{value:T}} impl<L,T> WebRenderSync<L> for Product<T> {{fn render(self,cx:&mut Cx)->Result{{html_sync! {{{{self.value}}}}.render(cx)}}}} impl<X,U> MdRenderSync<X> for Product<U> {{fn render_md(self,cx:&mut Cx)->Result{{md_sync! {{r###"{{self.value}}"###}}.render_md(cx)}}}}"####
    );
    assert!(lint(&generic).is_empty());
    let refs = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###""###}.render_md(cx)"####,
    )
    .replace("MdRenderSync for Product", "MdRenderSync for &Product");
    assert!(lint(&refs).is_empty());
}

#[test]
fn incomplete_module_graph_does_not_create_a_counterpart_requirement() {
    for (render_trait, method, template) in [
        ("WebRenderSync", "render", "html_sync! {{self.title}}"),
        (
            "MdRenderSync",
            "render_md",
            r####"md_sync! {r###"{self.title}"###}"####,
        ),
    ] {
        let source = format!("{IMPORTS} mod missing;struct Product {{title:String}} impl {render_trait} for Product {{fn {method}(self,cx:&mut Cx)->Result {{{template}.{method}(cx)}}}}");
        assert!(lint(&source).is_empty());
    }
}
#[test]
fn nested_inline_module_resolves_out_of_line_counterpart() {
    let root=format!("{IMPORTS} pub struct Product;impl WebRenderSync for Product {{fn render(self,cx:&mut Cx)->Result{{html_sync! {{{{text(\"Notice\")}}}}.render(cx)}}}} mod views {{mod markdown;}}");
    let md = format!(
        r####"{IMPORTS} use crate::Product;impl MdRenderSync for Product {{fn render_md(self,cx:&mut Cx)->Result{{md_sync! {{r###""###}}.render_md(cx)}}}}"####
    );
    assert_eq!(
        code(
            &multi(
                &[("src/lib.rs", &root), ("src/views/markdown.rs", &md)],
                &["src/views/markdown.rs"]
            ),
            "render/content-coverage"
        ),
        1
    );
}
#[test]
fn unknown_selector_is_distinct_from_stale_selector() {
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"omit!(&missing);md_sync! {r###""###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&src), "render/content-omit-unresolved"), 1);
    assert_eq!(code(&lint(&src), "render/content-omit-stale"), 0);
}

#[test]
fn async_outcomes_analyze_polled_output_but_unused_futures_never_count() {
    let src = fixture(
        "proa_core::RenderOutcome::pending(async move {html! {{self.title}}.render(cx).await})",
        r####"proa_core::RenderOutcome::pending(async move {md! {r###"{self.title}"###}.render_md(cx).await})"####,
    );
    assert!(lint(&src).is_empty());
    let bad=src.replace(r####"proa_core::RenderOutcome::pending(async move {md! {r###"{self.title}"###}.render_md(cx).await})"####,r####"let future=async move {md! {r###"{self.title}"###}.render_md(cx).await};md_sync! {r###""###}.render_md(cx)"####);
    assert_eq!(missing(&bad).len(), 1);
}
#[test]
fn another_grammar_registers_a_parser_and_reuses_targeted_omissions() {
    fn parser(tokens: proc_macro2::TokenStream) -> syn::Result<Vec<proa_dsl::md::TplNode>> {
        let expr: syn::Expr = syn::parse2(tokens)?;
        use syn::spanned::Spanned;
        let span = expr.span();
        Ok(vec![proa_dsl::md::TplNode::Expr(
            proa_dsl::md::TemplateExpr::rust(expr, span),
        )])
    }
    let mut options = ContentOptions::default();
    let mut t = options.targets[1].clone();
    t.name = "plain".into();
    t.display_name = "Plain text".into();
    t.traits = vec!["plain::PlainRender".into()];
    t.methods = vec!["render_plain".into()];
    t.templates = vec!["plain::plain".into()];
    t.syntax = TemplateSyntax::Custom(parser);
    options.targets.push(t);
    options.comparisons = vec![("html".into(), "plain".into())];
    let src=format!("{} impl plain::PlainRender for Product {{fn render_plain(self,cx:&mut Cx)->Result{{plain::plain! {{self.title}}.render_plain(cx)}}}}",fixture("html_sync! {{self.title} {RestockNotice::new(self.data)}}.render(cx)",r####"md_sync! {r###""###}.render_md(cx)"####));
    let p = PathBuf::from("/fixture/src/lib.rs");
    let run = |s: String| {
        lint_sources(
            &[(p.clone(), s)],
            &BTreeSet::from([p.clone()]),
            false,
            &options,
        )
    };
    assert_eq!(code(&run(src.clone()), "render/content-coverage"), 1);
    let intentional = src.replace(
        "plain::plain! {self.title}",
        "omit!(RestockNotice,from=\"html\");plain::plain! {self.title}",
    );
    assert!(run(intentional).is_empty());
}

#[test]
fn constructor_argument_roles_and_literals_are_not_field_set_equality() {
    for (html, md) in [
        (
            "RestockNotice::new(self.data,true)",
            "RestockNotice::new(self.data,false)",
        ),
        (
            "RestockNotice {at:self.title,description:self.image}",
            "RestockNotice {at:self.image,description:self.title}",
        ),
        (
            r#"RestockNotice::new(proa_macros::text!("({})", self.title))"#,
            r#"RestockNotice::new(proa_macros::text!("[{}]", self.title))"#,
        ),
    ] {
        let src = fixture(
            &format!("html_sync! {{{{{html}}}}}.render(cx)"),
            &format!(r####"md_sync! {{r###"{{{md}}}"###}}.render_md(cx)"####),
        );
        assert_eq!(code(&lint(&src), "render/content-coverage-unchecked"), 1);
        assert!(missing(&src).is_empty());
    }
}
#[test]
fn generic_non_render_bounds_and_execution_variants_are_explicit() {
    let src = format!(
        r####"{IMPORTS} struct Product<T>{{value:T}} impl<T:Clone> WebRenderSync for Product<T>{{fn render(self,cx:&mut Cx)->Result{{html_sync! {{{{self.value}}}}.render(cx)}}}} impl<U:Copy> MdRenderSync for Product<U>{{fn render_md(self,cx:&mut Cx)->Result{{md_sync! {{r###"{{self.value}}"###}}.render_md(cx)}}}}"####
    );
    assert_eq!(code(&lint(&src), "render/content-coverage-unchecked"), 1);
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###"{self.title}"###}.render_md(cx)"####,
    );
    let variant="impl WebRenderSend for Product {fn render_send(self,cx:&mut Cx)->Result{html_sync! {{self.title}}.render_send(cx)}}";
    assert!(lint(&format!("{src}{variant}")).is_empty());
    let different = variant.replace("self.title", "self.image");
    assert_eq!(
        code(
            &lint(&format!("{src}{different}")),
            "render/content-coverage-unchecked"
        ),
        1
    );
}
#[test]
fn macro_declared_components_are_identified_from_lexical_render_impls() {
    let src=fixture("html_sync! {{RestockNotice::new(self.data)}}.render(cx)",r####"md_sync! {r###""###}.render_md(cx)"####).replace("struct Product {title: String, data: Data, stock:u32, items: Vec<Data>, image: String}","component!(Product);").replace("struct RestockNotice;","component!(RestockNotice);impl WebRenderSync for RestockNotice {fn render(self,cx:&mut Cx)->Result{html_sync! {}.render(cx)}}");
    assert_eq!(missing(&src).len(), 1);
}

#[test]
fn skip_is_available_for_unresolved_types_and_status_is_honest() {
    let src=format!("{IMPORTS} use external::Product;#[proa_macros::content(skip)] impl MdRenderSync for Product {{fn render_md(self,cx:&mut Cx)->Result{{summary(self).render_md(cx)}}}}");
    assert!(lint(&src).is_empty());
    let options = ContentOptions {
        report_status: true,
        ..Default::default()
    };
    let p = PathBuf::from("/fixture/src/lib.rs");
    let d = lint_sources(&[(p.clone(), src)], &BTreeSet::from([p]), false, &options);
    assert_eq!(code(&d, "render/content-status"), 1);
    assert!(d[0].message.contains("exempt"));
}
#[test]
fn removing_source_impl_makes_its_omission_stale_without_forcing_a_pair() {
    let src = format!(
        r####"{IMPORTS} struct Product;impl MdRenderSync for Product{{fn render_md(self,cx:&mut Cx)->Result{{omit!("notice");md_sync!{{r###""###}}.render_md(cx)}}}}"####
    );
    let d = lint(&src);
    assert_eq!(code(&d, "render/content-omit-stale"), 1);
    assert_eq!(d.len(), 1);
}
#[test]
fn package_entry_points_keep_equal_names_separate() {
    let a = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###"{self.title}"###}.render_md(cx)"####,
    );
    let b = format!(
        r####"{IMPORTS} struct Product;impl MdRenderSync for Product{{fn render_md(self,cx:&mut Cx)->Result{{md_sync! {{r###""###}}.render_md(cx)}}}}"####
    );
    let files = [("a/src/lib.rs", a.as_str()), ("b/src/lib.rs", b.as_str())];
    assert!(multi(&files, &["b/src/lib.rs"]).is_empty());
}
#[test]
fn actual_product_fixture_and_real_incident_report_deletions_are_caught() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../proa_macros/tests/content_coverage.rs");
    let source = std::fs::read_to_string(&path).unwrap();
    let options = ContentOptions {
        root: Some(path.parent().unwrap().into()),
        ..Default::default()
    };
    let reporting = BTreeSet::from([discover::absolute(&path)]);
    let pristine = lint_sources(
        &[(path.clone(), source.clone())],
        &reporting,
        true,
        &options,
    );
    assert_eq!(code(&pristine, "render/content-coverage"), 0);
    assert_eq!(code(&pristine, "render/content-coverage-unchecked"), 0);
    let mutated = source.replace("{restock}", "");
    let d = lint_sources(&[(path.clone(), mutated)], &reporting, true, &options);
    assert_eq!(code(&d, "render/content-coverage"), 1);
    assert!(d[0].message.contains("RestockNotice"));
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../examples/mcp-incident-desk/src/components/issue_report/issue_report.rs");
    let source = std::fs::read_to_string(&path).unwrap();
    // The report composes its sections as a tuple; dropping one element is
    // the Markdown view forgetting that section.
    assert!(source.contains("Impact::new(self.data),"));
    let mutated = source.replace("Impact::new(self.data),", "");
    let d = lint_sources(
        &[(path.clone(), mutated)],
        &BTreeSet::from([discover::absolute(&path)]),
        false,
        &ContentOptions::default(),
    );
    assert!(d.iter().any(|d| d.code == "render/content-coverage"
        && d.message.contains("IssueReport")
        && d.message.contains("Impact")));
}
#[test]
fn rust_and_cooked_markdown_ranges_select_authored_conditions() {
    let src = fixture(
        "html_sync! {{if self.stock==0 {html_sync! {{self.title}}}}}.render(cx)",
        r#"md_sync! {"\n    🦀 {if self.stock>0 {{self.title}}}\n"}.render_md(cx)"#,
    );
    let d = lint(&src);
    let d = d
        .iter()
        .find(|d| d.code == "render/content-coverage-unchecked")
        .unwrap();
    let range = &d.labels[0].range;
    let line = src.lines().nth(range.line - 1).unwrap();
    assert_eq!(
        line.chars()
            .skip(range.column - 1)
            .take(range.end_column - range.column)
            .collect::<String>(),
        "self.stock>0"
    );
}

#[test]
fn guard_aliases_keep_definition_time_provenance_and_helpers_stay_unknown() {
    let src = fixture(
        "let show=self.stock==0;html_sync! {{if show {html_sync! {{self.title}}}}}.render(cx)",
        r####"let visible=self.stock==0;md_sync! {r###"{if visible {{self.title}}}"###}.render_md(cx)"####,
    );
    assert!(lint(&src).is_empty());
    let opaque=fixture("let show=first_policy(self.stock);html_sync! {{if show {html_sync! {{self.title}}}}}.render(cx)",r####"let show=second_policy(self.stock);md_sync! {r###"{if show {{self.title}}}"###}.render_md(cx)"####);
    assert_eq!(code(&lint(&opaque), "render/content-coverage-unchecked"), 1);
    let shadowed = fixture(
        "html_sync! {{if self.stock==0 {html_sync! {{self.title}}}}}.render(cx)",
        r####"let stock=self.stock;let show=stock==0;let stock=self.image;md_sync! {r###"{if show {{self.title}}}"###}.render_md(cx)"####,
    );
    assert!(lint(&shadowed).is_empty());
}
#[test]
fn missing_child_primary_is_the_template_and_alias_evidence_is_at_the_sink() {
    let src = fixture(
        "let child=RestockNotice::new(self.data);html_sync! {{child}}.render(cx)",
        r####"let notice=RestockNotice::new(self.data);md_sync! {r###""###}.render_md(cx)"####,
    );
    let d = missing(&src);
    assert_eq!(d.len(), 1);
    let start = &d[0].labels[0].range;
    let primary = src
        .lines()
        .nth(start.line - 1)
        .unwrap()
        .chars()
        .skip(start.column - 1)
        .take(8)
        .collect::<String>();
    assert_eq!(primary, "md_sync!");
    let evidence = &d[0].labels[1].range;
    let text = src
        .lines()
        .nth(evidence.line - 1)
        .unwrap()
        .chars()
        .skip(evidence.column - 1)
        .take(evidence.end_column - evidence.column)
        .collect::<String>();
    assert_eq!(text, "child");
}

#[test]
fn structural_guards_and_opaque_direct_writes_are_distinct() {
    let src = fixture(
        "html_sync! {{if self.stock==0 {html_sync! {{self.title}}}else{()}}}.render(cx)",
        r####"md_sync! {r###"{if self.stock>0 {md_sync! {r#"{self.title}"#}}else{()}}"###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&src), "render/content-coverage-unchecked"), 1);
    let direct = fixture(
        "write_html(self.data,cx);Ok(())",
        "write_md(self.data,cx);Ok(())",
    );
    let diagnostics = lint(&direct);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].severity, Severity::Info);
}
#[test]
fn one_opaque_boundary_retains_evidence_for_all_unchecked_children() {
    let src = fixture(
        "html_sync! {{RestockNotice::new(self.data)} {Impact::new(self.data)}}.render(cx)",
        "summary().render_md(cx)",
    );
    let d = lint(&src);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].labels.len(), 3);
    assert!(d[0].message.contains("2 HTML contributions"));
    assert!(d[0].labels[1].message.contains("RestockNotice"));
    assert!(d[0].labels[2].message.contains("Impact"));
}

#[test]
fn loop_exits_compound_assignment_and_obvious_mutation_are_unchecked() {
    let html = "html_sync! {{for item in self.items {html_sync! {{item}}}}}.render(cx)";
    let md = "md_sync! { r#\"{for item in self.items { if item.stop {break;} md_sync! { \"{item}\" } }}\"# }.render_md(cx)";
    assert_eq!(
        code(
            &lint(&fixture(html, md)),
            "render/content-coverage-unchecked"
        ),
        1
    );
    let src = fixture(
        "html_sync! {{self.stock}}.render(cx)",
        r####"let stock=self.stock;stock+=1;md_sync! {r###"{stock}"###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&src), "render/content-coverage-unchecked"), 1);
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"let title=self.title.clone();title.push('x');md_sync! {r###"{title}"###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&src), "render/content-coverage-unchecked"), 1);
}
#[test]
fn item_macro_discovery_does_not_create_a_counterpart_requirement() {
    let source=format!("{IMPORTS} struct Product;generate_md!(Product);impl WebRenderSync for Product{{fn render(self,cx:&mut Cx)->Result{{html_sync! {{}}.render(cx)}}}}");
    assert!(lint(&source).is_empty());
}

#[test]
fn child_presentation_fields_can_differ_without_changing_content_inputs() {
    let source = fixture(
        "html_sync! {{RestockNotice {data:self.data,class:self.image}}}.render(cx)",
        r####"md_sync! {r###"{RestockNotice {data:self.data,class:None}}"###}.render_md(cx)"####,
    );
    assert!(lint(&source).is_empty());
}
#[test]
fn missing_field_repair_names_the_field_or_its_local_instead_of_self() {
    let source = fixture(
        "html_sync! {<img src={self.image} alt=\"\" />}.render(cx)",
        r####"md_sync! {r###"{self.title}"###}.render_md(cx)"####,
    );
    let diagnostics = missing(&source);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].help.as_deref(),
        Some("render `self.image` in the Markdown view")
    );
    let with_local = source.replace(
        r####"md_sync! {r###"{self.title}"###}"####,
        r####"let image=self.image;md_sync! {r###"{self.title}"###}"####,
    );
    let diagnostics = missing(&with_local);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].help.as_deref(),
        Some("add `{image}` to the Markdown template; constructing or testing a value does not render it")
    );
}

#[test]
fn omission_suggestions_never_use_method_calls_or_collection_pseudo_paths() {
    let source = fixture(
        "html_sync! {{self.items.len()}}.render(cx)",
        r####"let count=self.items.len();md_sync! {r###""###}.render_md(cx)"####,
    );
    let d = missing(&source);
    assert_eq!(d.len(), 1);
    for suggestion in &d[0].suggestions {
        let tokens = suggestion
            .replacement
            .trim()
            .strip_prefix("proa_macros::omit!(")
            .unwrap()
            .strip_suffix(");")
            .unwrap();
        assert!(syn::parse_str::<proa_dsl::content::OmitContent>(tokens).is_ok());
    }
    let field = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"md_sync! {r###""###}.render_md(cx)"####,
    );
    let d = missing(&field);
    assert_eq!(
        d[0].suggestions[0].replacement,
        "proa_macros::omit!(self.title);"
    );
}

#[test]
fn nested_library_named_module_is_not_another_cargo_entry_point() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(temp.path().join("src/view")).unwrap();
    std::fs::write(
        temp.path().join("Cargo.toml"),
        "[package]\nname=\"fixture\"\nversion=\"0.1.0\"\n",
    )
    .unwrap();
    let root=format!("{IMPORTS} pub struct Product;impl WebRenderSync for Product{{fn render(self,cx:&mut Cx)->Result{{html_sync! {{{{text(\"Notice\")}}}}.render(cx)}}}} #[path=\"view/lib.rs\"] mod view;");
    let view = format!(
        r####"{IMPORTS} use crate::Product;impl MdRenderSync for Product{{fn render_md(self,cx:&mut Cx)->Result{{md_sync! {{r###""###}}.render_md(cx)}}}}"####
    );
    std::fs::write(temp.path().join("src/lib.rs"), root).unwrap();
    let path = temp.path().join("src/view/lib.rs");
    std::fs::write(&path, view).unwrap();
    let d = super::lint_paths(&[path], false, &ContentOptions::default()).unwrap();
    assert_eq!(code(&d, "render/content-coverage"), 1);
    assert_eq!(code(&d, "render/content-coverage-unchecked"), 0);
}

#[test]
fn destructuring_preserves_individual_inputs_and_condition_identity() {
    let src = fixture(
        "html_sync! {{self.title} {self.image}}.render(cx)",
        r####"let (title,image)=(self.title,self.image);md_sync! {r###"{image}"###}.render_md(cx)"####,
    );
    let d = missing(&src);
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("self.title"));
    let src=fixture("let Product{stock,..}=self;html_sync! {{if stock==0 {html_sync! {{self.title}}}}}.render(cx)",r####"let Product{stock,..}=self;md_sync! {r###"{if stock==0 {{self.title}}}"###}.render_md(cx)"####);
    assert!(lint(&src).is_empty());
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"let RestockNotice{at}=RestockNotice {at:self.title};md_sync! {r###"{at}"###}.render_md(cx)"####,
    );
    assert!(lint(&src).is_empty());
    let opaque = fixture(
        "html_sync! {{RestockNotice::new(self.data)}}.render(cx)",
        r####"let RestockNotice{at}=RestockNotice::new(self.data);md_sync! {r###"{at}"###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&opaque), "render/content-coverage-unchecked"), 1);
}

#[test]
fn unsupported_shadowing_patterns_never_reuse_outer_variable_provenance() {
    let src = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"let title=self.title;let [title,..]=opaque(self.items);md_sync! {r###"{title}"###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&src), "render/content-coverage-unchecked"), 1);
    assert!(missing(&src).is_empty());
}
#[test]
fn an_unresolved_single_target_is_not_a_counterpart_warning() {
    let src=format!("{IMPORTS} use external::Product;impl MdRenderSync for Product{{fn render_md(self,cx:&mut Cx)->Result{{summary(self).render_md(cx)}}}}");
    assert!(lint(&src).is_empty());
}

#[test]
fn opaque_tuple_destructuring_does_not_render_the_whole_constructed_child() {
    let source = fixture(
        "html_sync! {{RestockNotice::new(self.data)}}.render(cx)",
        r####"let (value,)=RestockNotice::new(self.data);md_sync! {r###"{value}"###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&source), "render/content-coverage-unchecked"), 1);
}

#[test]
fn locally_shadowed_render_trait_paths_are_not_registered_external_targets() {
    let source = format!(
        r####"{IMPORTS} mod proa_core {{pub trait WebRenderSync{{}} pub trait MdRenderSync{{}}}} struct Product;impl proa_core::WebRenderSync for Product{{fn render(self,cx:&mut Cx)->Result{{html_sync! {{{{text("Notice")}}}}.render(cx)}}}} impl proa_core::MdRenderSync for Product{{fn render_md(self,cx:&mut Cx)->Result{{md_sync! {{r###""###}}.render_md(cx)}}}}"####
    );
    assert!(lint(&source).is_empty());
}

#[test]
fn unresolved_render_contexts_and_context_presence_are_not_coverage_proofs() {
    let source = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r####"let wrapper=Some(cx);md_sync! {r###"{self.title}"###}.render_md(wrapper.unwrap())"####,
    );
    assert_eq!(code(&lint(&source), "render/content-coverage-unchecked"), 1);
    assert!(missing(&source).is_empty());
    let source = fixture(
        "html_sync! {{if cx.show {html_sync! {{self.title}}}}}.render(cx)",
        r####"md_sync! {r###"{if cx.show {{self.title}}}"###}.render_md(cx)"####,
    );
    assert_eq!(code(&lint(&source), "render/content-coverage-unchecked"), 1);
}

#[test]
fn child_types_resolve_imports_without_confusing_value_bindings() {
    let source = "html_sync! {{RestockNotice::new(self.data)}}.render(cx)";
    let target = r####"omit!(Notice);md_sync! {r###""###}.render_md(cx)"####;
    let valid = format!(
        "use crate::RestockNotice as Notice;{}",
        fixture(source, target)
    );
    assert!(lint(&valid).is_empty());
    let unrelated = valid.replace(
        "use crate::RestockNotice as Notice;",
        "use crate::Impact as Notice;",
    );
    assert_eq!(code(&lint(&unrelated), "render/content-omit-stale"), 1);
    assert_eq!(code(&lint(&unrelated), "render/content-coverage"), 1);
    // A value with this name does not change which type the marker selects.
    let shadowed = valid.replace("omit!", "let Notice=|| ();omit!");
    assert!(lint(&shadowed).is_empty());
    let unresolved = valid.replace("omit!(Notice)", "omit!(MissingNotice)");
    assert_eq!(
        code(&lint(&unresolved), "render/content-omit-unresolved"),
        1
    );
    assert_eq!(code(&lint(&unresolved), "render/content-coverage"), 1);
}

#[test]
fn child_type_suggestions_include_lifetimes_and_never_guess_generic_arguments() {
    let source = fixture(
        "html_sync! {{RestockNotice::new(self.data)}}.render(cx)",
        r####"md_sync! {r###""###}.render_md(cx)"####,
    );
    let lifetimes = source.replace(
        "struct RestockNotice;",
        "struct RestockNotice<'a>{at:&'a str}",
    );
    let d = missing(&lifetimes);
    assert_eq!(
        d[0].suggestions[0].replacement,
        "proa_macros::omit!(crate::RestockNotice<'_>);"
    );
    let generics = source.replace("struct RestockNotice;", "struct RestockNotice<T>{value:T}");
    assert!(missing(&generics)[0].suggestions.is_empty());
    let attempted = generics.replace("md_sync!", "omit!(RestockNotice<String>);md_sync!");
    assert_eq!(code(&lint(&attempted), "render/content-omit-unresolved"), 1);
    assert_eq!(missing(&attempted).len(), 1);

    let local = generics.replace(
        "md_sync!",
        "let notice=RestockNotice::new(self.data);md_sync!",
    );
    assert_eq!(
        missing(&local)[0].suggestions[0].replacement,
        "proa_macros::omit!(&notice);"
    );
    let d = missing(&local);
    let fix = &d[0].suggestions[0];
    assert!(fix.message.contains("after `notice` is declared"));
    let offset = crate::source::SourceMap::new(&local)
        .byte_for_line_column(fix.range.line, fix.range.column - 1)
        .unwrap();
    let mut acknowledged = local.clone();
    acknowledged.insert_str(offset, &fix.replacement);
    assert_eq!(code(&lint(&acknowledged), "render/content-coverage"), 0);
    assert_eq!(
        code(&lint(&acknowledged), "render/content-omit-unresolved"),
        0
    );
}

#[test]
fn literal_copy_matches_markdown_blocks_and_links_without_annotations() {
    let source = fixture(
        r#"html_sync! { <h1>"Available soon"</h1><a href="/stock">"View stock"</a> }.render(cx)"#,
        r####"md_sync! {r###"# Available **soon**

[View stock](/stock)
"###}.render_md(cx)"####,
    );
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
    let deleted = source.replace("Available **soon**", "Available");
    assert_eq!(missing(&deleted).len(), 1);
    let missing_url = source.replace("[View stock](/stock)", "View stock");
    assert_eq!(missing(&missing_url).len(), 1);
}

#[test]
fn literal_omissions_are_explicit_and_detect_stale_exceptions() {
    let source = fixture(
        r#"html_sync! { <span aria-label="Loading"></span> }.render(cx)"#,
        r#"omit!("Loading"); md_sync! {""}.render_md(cx)"#,
    );
    assert!(lint(&source).is_empty());
    let stale = source.replace("aria-label=\"Loading\"", "aria-label=\"Working\"");
    assert_eq!(code(&lint(&stale), "render/content-omit-stale"), 1);
}

#[test]
fn proven_markdown_writers_preserve_child_coverage() {
    let source = fixture(
        "html_sync! {{self.title}}.render(cx)",
        "cx.md_block_boundary()?; cx.md_heading_with(1, |out| self.title.render_md(out))",
    )
    .replace("&mut Cx", "&mut proa_core::WebContext");
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
    let deleted = source.replace(
        "self.title.render_md(out)",
        "md_sync! {\"\"}.render_md(out)",
    );
    assert_eq!(missing(&deleted).len(), 1);
    let opaque = source.replace("md_heading_with", "custom_heading_with");
    assert_eq!(code(&lint(&opaque), "render/content-coverage-unchecked"), 1);
    let opaque_level = source.replace("md_heading_with(1,", "md_heading_with(custom_level(cx),");
    assert_eq!(
        code(&lint(&opaque_level), "render/content-coverage-unchecked"),
        1
    );
}

#[test]
fn typed_loader_fields_match_by_query_and_payload_not_local_spelling() {
    let source = fixture(
        "let html_data = cx.load_typed::<Data>(query()).await?; html_sync! {{html_data.title}}.render(cx)",
        "let markdown_data = cx.load_typed::<Data>(query()).await?; md_sync! {\"{markdown_data.title}\"}.render_md(cx)",
    ).replace("&mut Cx", "&mut proa_core::WebContext");
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
    let deleted = source.replace("{\"{markdown_data.title}\"}", "{\"\"}");
    assert_eq!(missing(&deleted).len(), 1);
    let changed_key = source.replace(
        "::<Data>(query()).await?; md_sync",
        "::<Data>(other_query()).await?; md_sync",
    );
    assert_eq!(missing(&changed_key).len(), 1);
    let generic = source.replace("::<Data>", "::<Data<First>>");
    let changed_type = generic.replace(
        "::<Data<First>>(query()).await?; md_sync",
        "::<Data<Second>>(query()).await?; md_sync",
    );
    assert_eq!(missing(&changed_type).len(), 1);
}

#[test]
fn optional_attributes_match_if_let_bindings_without_suppressing_missing_fields() {
    let source = r#"
use proa_core::{WebRenderSync, MdRenderSync, WebContext};
use proa_macros::{html_sync, md_sync};
struct Input { placeholder: Option<String> }
impl WebRenderSync for Input {
    fn render(self, cx: &mut WebContext) -> Result { html_sync! {<input placeholder={self.placeholder}/>} .render(cx) }
}
impl MdRenderSync for Input {
    fn render_md(self, cx: &mut WebContext) -> Result {
        if let Some(label) = self.placeholder { md_sync! {"{label}"}.render_md(cx)?; }
        Ok(())
    }
}
"#;
    assert!(lint(source).is_empty(), "{:?}", lint(source));
    let qualified = source.replace(
        "if let Some(label)",
        "if let std::option::Option::Some(label)",
    );
    assert!(lint(&qualified).is_empty(), "{:?}", lint(&qualified));
    let borrowed = source.replace("= self.placeholder {", "= self.placeholder.as_ref() {");
    assert!(lint(&borrowed).is_empty(), "{:?}", lint(&borrowed));
    let deleted = source.replace("md_sync! {\"{label}\"}", "md_sync! {\"\"}");
    assert_eq!(missing(&deleted).len(), 1);
    let guarded = source
        .replace("if let Some(label)", "if self.allowed { if let Some(label)")
        .replace("        Ok(())", "        } Ok(())");
    assert_eq!(
        code(&lint(&guarded), "render/content-coverage-unchecked"),
        1
    );
}

#[test]
fn only_fully_static_markup_is_inferred_for_the_framework_raw_adapter() {
    let source = fixture(
        "html_sync! {{proa_core::StaticRaw(ICON)} {self.title}}.render(cx)",
        "md_sync! {\"{self.title}\"}.render_md(cx)",
    );
    let source = format!("const ICON: &str = r#\"<svg aria-hidden=\"true\"><path d=\"M0 0L1 1\"/></svg>\"#;\n{source}");
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
    let dynamic_raw = source.replace(
        "proa_core::StaticRaw(ICON)",
        "proa_core::StaticRaw(self.image)",
    );
    assert_eq!(missing(&dynamic_raw).len(), 1);
    let opaque_raw = source.replace("proa_core::StaticRaw", "custom::StaticRaw");
    assert_eq!(missing(&opaque_raw).len(), 1);
    let erased_title = source.replace("md_sync! {\"{self.title}\"}", "md_sync! {\"\"}");
    assert_eq!(missing(&erased_title).len(), 1);
}

#[test]
fn ordinary_helpers_named_some_still_contribute_their_inputs() {
    let source = fixture(
        "html_sync! {{Some(self.title)}}.render(cx)",
        "md_sync! {\"\"}.render_md(cx)",
    );
    let source = format!("fn Some(value: String) -> String {{ value }}\n{source}");
    assert_eq!(missing(&source).len(), 1);
}

#[test]
fn child_options_and_unit_variants_keep_input_identity() {
    let source = fixture(
        "html_sync! {{RestockNotice { size: Some(Size::Small), id: None }}}.render(cx)",
        "md_sync! {\"{RestockNotice { size: Some(Size::Small), id: None }}\"}.render_md(cx)",
    );
    let source = format!("enum Size {{ Small, Large }}\n{source}");
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
    let changed = source.replace(
        "size: Some(Size::Small), id: None }}\"}.render_md",
        "size: Some(Size::Large), id: None }}\"}.render_md",
    );
    assert_eq!(
        code(&lint(&changed), "render/content-coverage-unchecked"),
        1
    );
    let deleted = source.replace(
        "md_sync! {\"{RestockNotice { size: Some(Size::Small), id: None }}\"}",
        "md_sync! {\"\"}",
    );
    assert_eq!(missing(&deleted).len(), 1);
    let unknown = source.replace("Size::Small", "external::Size::Small");
    assert_eq!(
        code(&lint(&unknown), "render/content-coverage-unchecked"),
        1
    );
    let shadowed = format!("const None: &str = \"visible\";\n{source}");
    assert!(lint(&shadowed).is_empty());
}

#[test]
fn raw_markup_constants_cannot_override_shadowing_or_configuration() {
    let source = fixture(
        "html_sync! {{proa_core::StaticRaw(ICON)} {self.title}}.render(cx)",
        "md_sync! {\"{self.title}\"}.render_md(cx)",
    );
    let constant = "const ICON: &str = r#\"<svg aria-hidden=\"true\"/>\"#;";
    for prefix in [
        format!("#[cfg(feature=\"icon\")] {constant}"),
        format!("#[cfg_attr(feature=\"icon\", cfg(unix))] {constant}"),
        format!("{constant}\nconst ICON: &str = other();"),
    ] {
        let conditional = format!("{prefix}\n{source}");
        assert_eq!(missing(&conditional).len(), 1, "{:?}", lint(&conditional));
    }
    let shadowed = format!(
        "{constant}\n{}",
        source.replace("html_sync!", "let ICON = self.image; html_sync!")
    );
    let diagnostics = missing(&shadowed);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].message.contains("self.image"));
}

#[test]
fn inline_code_projection_is_supported_but_arbitrary_callbacks_are_opaque() {
    let source = fixture(
        "html_sync! {{self.title}}.render(cx)",
        "cx.write_md_inline_code(Some(self.title).as_ref().map_or(\"\", proa_core::MdCodeContent::md_code_content))",
    ).replace("&mut Cx", "&mut proa_core::WebContext");
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
    let deleted = source.replace("cx.write_md_inline_code(Some(self.title).as_ref().map_or(\"\", proa_core::MdCodeContent::md_code_content))", "cx.write_md_inline_code(\"\")");
    assert_eq!(missing(&deleted).len(), 1);
    let callback = source.replace(
        "proa_core::MdCodeContent::md_code_content",
        "custom::md_code_content",
    );
    assert_eq!(
        code(&lint(&callback), "render/content-coverage-unchecked"),
        1
    );
}

#[test]
fn context_url_and_application_url_helpers_track_rendered_inputs() {
    let source = fixture(
        "html_sync! { <a href={cx.url(self.image)}>{self.title}</a> }.render(cx)",
        r####"let url = cx.url(self.image); md_sync! {r###"[{self.title}]({url})"###}.render_md(cx)"####,
    )
    .replace("&mut Cx", "&mut proa_core::WebContext");
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
    let missing_path = source.replace("let url = cx.url(self.image);", "let url = \"/other\";");
    assert_eq!(missing(&missing_path).len(), 1);
    let unknown = source.replace("cx.url(self.image)", "self.data.url(self.image)");
    assert!(lint(&unknown).is_empty(), "{:?}", lint(&unknown));
    let shadowed = source.replace("&mut proa_core::WebContext", "&mut ApplicationContext");
    assert!(code(&lint(&shadowed), "render/content-coverage-unchecked") > 0);
}

#[test]
fn context_url_in_an_imperative_branch_is_preparation_without_hiding_content() {
    let source = fixture(
        "if self.stock == 0 { let url = cx.url(self.image); html_sync! { <a href={url}>{self.title}</a> }.render(cx) } else { html_sync! {}.render(cx) }",
        r####"if self.stock == 0 { let url = cx.url(self.image); md_sync! {r###"[{self.title}]({url})"###}.render_md(cx) } else { md_sync! {r###""###}.render_md(cx) }"####,
    ).replace("&mut Cx", "&mut proa_core::WebContext");
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
    let deleted = source.replace(
        "let url = cx.url(self.image); md_sync!",
        r#"let url = "/other"; md_sync!"#,
    );
    assert_eq!(missing(&deleted).len(), 1);
}

#[test]
fn nested_markdown_diagnostics_compose_literal_source_maps() {
    let nested = r####"md_sync! { r###"
        🦀 { md_sync! { r#"
            {md_sync! { "\n🦀 {if self.stock>0 {self.title}}\n" }}
            "# } }
        "### }.render_md(cx)"####;
    for body in [nested.to_owned(), nested.replace('\n', "\r\n")] {
        let src = fixture(
            "html_sync! {{if self.stock==0 {html_sync! {{self.title}}}}}.render(cx)",
            &body,
        );
        let diagnostics = lint(&src);
        let diagnostic = diagnostics
            .iter()
            .find(|d| d.code == "render/content-coverage-unchecked")
            .unwrap();
        let range = &diagnostic.labels[0].range;
        let expected_line = src
            .lines()
            .position(|line| line.contains("self.stock>0"))
            .unwrap()
            + 1;
        assert_eq!(range.line, expected_line, "{diagnostics:#?}");
        let selected: String = src
            .lines()
            .nth(range.line - 1)
            .unwrap()
            .chars()
            .skip(range.column - 1)
            .take(range.end_column - range.column)
            .collect();
        assert_eq!(selected, "self.stock>0");
    }
}

#[test]
fn text_macros_track_formatted_inputs_and_ordinary_copy() {
    let source = fixture(
        r#"html_sync! { <p>{proa_macros::text!("Stock: {:03}", self.stock)}</p> }.render(cx)"#,
        r####"md_sync! {r###"Stock: {self.stock}"###}.render_md(cx)"####,
    );
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
    let deleted = source.replace("Stock: {self.stock}", "Stock:");
    let diagnostics = missing(&deleted);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].message.contains("self.stock"));
    let foreign = source.replace("proa_macros::text!", "foreign::text!");
    assert!(lint(&foreign)
        .iter()
        .any(|d| d.code == "render/content-coverage-unchecked" && d.severity == Severity::Info));
}

#[test]
fn repeated_inputs_do_not_impose_output_cardinality() {
    let source = fixture(
        "html_sync! {<img alt={self.title} /><h1>{self.title}</h1>}.render(cx)",
        "md_sync! {\"# {self.title}\"}.render_md(cx)",
    );
    assert!(lint(&source).is_empty());
    assert_eq!(missing(&source.replace("# {self.title}", "")).len(), 1);
}

#[test]
fn text_macro_child_inputs_preserve_literal_copy() {
    for text in [
        r#"proa_macros::text!("Before")"#,
        r#"proa_macros::text!("Before: {}", self.stock)"#,
    ] {
        let html = format!("html_sync! {{{{RestockNotice::new({text})}}}}.render(cx)");
        for (markdown, expected_code) in [
            (
                format!(
                    r####"md_sync! {{r###"{{RestockNotice::new({text})}}"###}}.render_md(cx)"####
                ),
                "render/content-coverage-unchecked",
            ),
            (
                format!("summary({text}).render_md(cx)"),
                "render/content-coverage",
            ),
        ] {
            let matching = lint(&fixture(&html, &markdown));
            assert!(matching.is_empty(), "{text}: {matching:?}");

            let changed = lint(&fixture(&html, &markdown.replace("Before", "After")));
            assert_eq!(code(&changed, expected_code), 1, "{text}: {changed:?}");
        }
    }
}

#[test]
fn punctuation_only_child_inputs_do_not_require_literal_contributions() {
    for input in [
        r#"proa_macros::text!("{} - {}", self.title, self.stock)"#,
        r#"proa_macros::text!("({})", self.title)"#,
        r#"self.title, " - ", self.stock"#,
    ] {
        let html = format!("html_sync! {{{{RestockNotice::new({input})}}}}.render(cx)");
        let markdown = format!("summary({input}).render_md(cx)");
        let matching = lint(&fixture(&html, &markdown));
        assert!(matching.is_empty(), "{input}: {matching:?}");

        let changed = fixture(&html, &markdown.replace("self.title", "self.image"));
        assert_eq!(missing(&changed).len(), 1, "{input}");
    }
}

#[test]
fn constants_dereferences_and_url_children_need_no_content_markers() {
    let source = fixture(
        "html_sync! {{TITLE}<img src={self.image} />{for item in self.items {html_sync! {{*item}}}}}.render(cx)",
        r####"md_sync! {r###"{TITLE} ![]({Url(self.image)}) {for item in self.items {md_sync! {"{*item}"}}}"###}.render_md(cx)"####,
    );
    let source = format!(r#"const TITLE: &str = "Product"; struct Url(String); {source}"#);
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
    let deleted = source.replace("![]({Url(self.image)})", "");
    assert_eq!(missing(&deleted).len(), 1);
}

#[test]
fn document_head_and_stylesheets_are_outside_body_content_coverage() {
    let source = fixture(
        "html_sync! {<html><head><title>{self.title}\" - Site\"</title></head><body><link rel=\"stylesheet\" href={self.image} /><h1>{self.title}</h1></body></html>}.render(cx)",
        "md_sync! {\"# {self.title}\"}.render_md(cx)",
    );
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
    assert_eq!(missing(&source.replace("# {self.title}", "")).len(), 1);
}

#[test]
fn helper_literals_cover_child_inputs_and_changed_literals_remain_missing() {
    for literal in [r#""Notice""#, r#""  Notice   text  ""#, "42", "true", "'!'"] {
        let source = fixture(
            &format!("html_sync! {{{{RestockNotice::new(self.data, {literal})}}}}.render(cx)"),
            &format!("summary(self.data, {literal}).render_md(cx)"),
        );
        assert!(lint(&source).is_empty(), "{literal}: {:?}", lint(&source));
        let changed = source.replace(
            &format!("summary(self.data, {literal})"),
            "summary(self.data, self.image)",
        );
        assert_eq!(missing(&changed).len(), 1, "{literal}");
    }
}

#[test]
fn helper_child_guard_differences_are_warnings_in_both_directions() {
    for (html, markdown) in [
        ("html_sync! {{if self.stock > 0 {html_sync! {{RestockNotice::new(self.data, \"Notice\")}}}}}.render(cx)", "summary(self.data, \"Notice\").render_md(cx)"),
        ("html_sync! {{RestockNotice::new(self.data, \"Notice\")}}.render(cx)", "if self.stock > 0 { summary(self.data, \"Notice\").render_md(cx) } else { Ok(()) }"),
    ] {
        let diagnostics = lint(&fixture(html, markdown));
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].code, "render/content-coverage-unchecked");
        assert_eq!(diagnostics[0].severity, Severity::Warning);
        assert!(diagnostics[0].message.contains("different presence conditions"));
    }
}

#[test]
fn facade_imports_preserve_coverage_and_detect_omitted_inputs() {
    let original = fixture(
        "html_sync! {{self.title}}.render(cx)",
        r#"md_sync! {"{self.title}"}.render_md(cx)"#,
    )
    .replace("proa_core::", "proa::")
    .replace("proa_macros::", "proa::");
    assert!(lint(&original).is_empty());
    let changed = original.replace(r#"md_sync! {"{self.title}"}"#, r#"md_sync! {""}"#);
    let diagnostics = missing(&changed);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].suggestions[0].replacement,
        "proa::omit!(self.title);"
    );
    let facade_imports = IMPORTS
        .replace("proa_core::", "proa::")
        .replace("proa_macros::", "proa::");
    let grouped_imports = format!(
        "use {{ {} }};",
        facade_imports.replace("use ", "").replace(';', ",")
    );
    let grouped = changed.replace(&facade_imports, &grouped_imports);
    let grouped_diagnostics = missing(&grouped);
    assert_eq!(grouped_diagnostics.len(), 1);
    assert_eq!(
        grouped_diagnostics[0].suggestions[0].replacement,
        "proa::omit!(self.title);"
    );
    let qualified = changed
        .replace("html_sync!", "proa::html_sync!")
        .replace("md_sync!", "proa::md_sync!");
    assert_eq!(missing(&qualified).len(), 1);
}

#[test]
fn markdown_image_alt_and_link_labels_match_across_dynamic_destinations() {
    let matched = fixture(
        r#"html_sync! { <img src={self.image} alt="Brand" /><a href={self.title}>"Docs"</a> }.render(cx)"#,
        r####"md_sync! { r###"![Brand]({self.image}) [Docs]({self.title})"### }.render_md(cx)"####,
    );
    assert!(missing(&matched).is_empty(), "{:?}", lint(&matched));

    let wrong_alt = matched.replace("![Brand]", "![Other]");
    let diagnostics = missing(&wrong_alt);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(diagnostics[0].message.contains("Brand"), "{diagnostics:?}");
}

#[test]
fn suspense_fallbacks_are_placeholders_not_content() {
    let markdown = r####"md_sync! {r###"{Impact::new(self.data)}"###}.render_md(cx)"####;
    for import in [
        "use proa::Suspense;",
        "use proa::Suspense as Boundary;",
        "use proa::stream::Suspense;",
        "use proa_stream::Suspense;",
        "use proa::stream::Suspense as Boundary;",
    ] {
        for html in [
            // A skeleton component, an inline skeleton, and a bound boundary.
            "html_sync! {{Suspense::new(Impact::new(self.data), RestockNotice)}}.render(cx)",
            r#"html_sync! {{Suspense::new(Impact::new(self.data), html_sync! {<p aria-label="Busy">"Loading stats..."</p>})}}.render(cx)"#,
            r#"let stats = Suspense::new(Impact::new(self.data), html_sync! {<p>"Loading stats..."</p>}); html_sync! {<section>{stats}</section>}.render(cx)"#,
        ] {
            let html = if import.ends_with("as Boundary;") {
                html.replace("Suspense::new", "Boundary::new")
            } else {
                html.to_owned()
            };
            let source = format!("{import}\n{}", fixture(&html, markdown));
            assert!(lint(&source).is_empty(), "{html}: {:?}", lint(&source));

            // The boundary's child is still content the Markdown must render.
            let deleted = source.replace("{Impact::new(self.data)}", "");
            let diagnostics = missing(&deleted);
            assert_eq!(diagnostics.len(), 1, "{html}: {diagnostics:?}");
            assert!(diagnostics[0].message.contains("`Impact`"));
        }
    }
    let qualified = fixture(
        "html_sync! {{proa::stream::Suspense::new(Impact::new(self.data), RestockNotice)}}.render(cx)",
        markdown,
    );
    assert!(lint(&qualified).is_empty(), "{:?}", lint(&qualified));
    let wrapped = fixture(
        "html_sync! {{proa_stream::Suspense::new(Impact::new(self.data), RestockNotice)}}.render(cx)",
        r####"md_sync! {r###"{proa_stream::Suspense::new(Impact::new(self.data), ())}"###}.render_md(cx)"####,
    );
    assert!(lint(&wrapped).is_empty(), "{:?}", lint(&wrapped));
}

#[test]
fn only_the_framework_suspense_boundary_drops_its_second_argument() {
    // An application type that happens to be named `Suspense` keeps every
    // argument as an input, so a changed argument is still reported.
    let source = format!(
        "struct Suspense;\n{}",
        fixture(
            "html_sync! {{Suspense::new(self.data, self.title)}}.render(cx)",
            "summary(self.data).render_md(cx)",
        )
    );
    let diagnostics = missing(&source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(diagnostics[0].message.contains("`Suspense`"));
    let helper = fixture(
        "html_sync! {{boundary::new(self.data, self.title)}}.render(cx)",
        "summary(self.data).render_md(cx)",
    );
    assert_eq!(missing(&helper).len(), 1, "{:?}", lint(&helper));
}

#[test]
fn loaded_values_are_named_by_the_call_and_field_path_the_author_wrote() {
    let page = |load: &str, markdown: &str| {
        fixture(
            &format!("{load} html_sync! {{{{for issue in &payload.issues {{html_sync! {{{{issue.id}}{{issue.title.as_str()}}}}}}}}}}.render(cx)"),
            &format!("{load} {markdown}"),
        )
        .replace("&mut Cx", "&mut proa_core::WebContext")
    };
    for (load, call) in [
        (
            "let payload = cx.load_typed::<Data>(issues_key()).await?;",
            "cx.load_typed::<crate::Data>(crate::issues_key())",
        ),
        (
            "let payload: Arc<Data> = cx.load_typed(issues_key()).await?;",
            "cx.load_typed(crate::issues_key())",
        ),
        (
            "let payload = cx.load_typed::<Data>(issue_key(self.title)).await?;",
            "cx.load_typed::<crate::Data>(crate::issue_key(self.title))",
        ),
    ] {
        let covered = page(
            load,
            r####"md_sync! {r###"{for issue in &payload.issues {md_sync! {"- {issue.id} {issue.title.as_str()}\n"}}}"###}.render_md(cx)"####,
        );
        assert!(lint(&covered).is_empty(), "{load}: {:?}", lint(&covered));

        let diagnostics = missing(&covered.replace(" {issue.title.as_str()}", ""));
        assert_eq!(diagnostics.len(), 1, "{load}: {diagnostics:?}");
        let diagnostic = &diagnostics[0];
        assert_eq!(
            diagnostic.message,
            format!("`Product`'s Markdown view does not render `{call}.issues[].title` from its HTML view")
        );
        assert_eq!(
            diagnostic.help.as_deref(),
            Some(
                format!("render `title` for each item of `{call}.issues` in the Markdown view: loop over the same collection, and end the loop body with the expression or nested template that renders it")
                    .as_str()
            )
        );
        // No internal identity encoding reaches the terminal or JSON output.
        let rendered = diagnostic.to_string();
        assert!(!rendered.contains('@'), "{rendered}");
        assert!(
            rendered.contains(&format!("`{call}.issues[].title` rendered in HTML")),
            "{rendered}"
        );
    }
}

#[test]
fn unit_variants_are_named_by_their_path() {
    let source = format!(
        "enum Status {{ Open, Closed }}\n{}",
        fixture(
            "html_sync! {{Status::Open}{self.title}}.render(cx)",
            r#"md_sync! {"{self.title}"}.render_md(cx)"#,
        )
    );
    let diagnostics = missing(&source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(
        diagnostics[0].message.contains("`crate::Status::Open`"),
        "{}",
        diagnostics[0].message
    );
    assert!(!diagnostics[0].to_string().contains('@'));
}

#[test]
fn nested_templates_in_loop_slots_cover_loaded_item_fields() {
    let html = "let payload = cx.load_typed::<Data>(issues_key()).await?; html_sync! {<ul>{for issue in &payload.issues {html_sync! {<li>{issue.id}<b>{issue.title.as_str()}</b></li>}}}</ul>}.render(cx)";
    let load = "let payload = cx.load_typed::<Data>(issues_key()).await?;";
    for markdown in [
        // A nested template as the loop body's tail, in every supported form.
        r####"md_sync! {r###"
            {for issue in &payload.issues {
                md_sync! { r#"
                    - {issue.id} **{issue.title.as_str()}**
                    "#
                }
            }}
            "###}.render_md(cx)"####,
        r####"md_sync! {r###"{for issue in &payload.issues { md_sync! { "- {issue.id} **{issue.title.as_str()}**\n" } }}"###}.render_md(cx)"####,
        r####"md! {r###"{for issue in payload.issues.iter() { md! { "- {issue.id} **{issue.title.as_str()}**\n" } }}"###}.render_md(cx).resolve().await"####,
        r####"MdRenderSync::render_md(md_sync! {r###"{for issue in &payload.issues {
            let id = issue.id;
            let title = issue.title.as_str();
            proa_macros::md_sync! { "- {id} **{title}**\n" }
        }}"###}, cx)"####,
    ] {
        let source = fixture(html, &format!("{load} {markdown}"))
            .replace("&mut Cx", "&mut proa_core::WebContext");
        assert!(lint(&source).is_empty(), "{markdown}: {:?}", lint(&source));
        let deleted = source
            .replace(" **{issue.title.as_str()}**", "")
            .replace(" **{title}**", "");
        assert_eq!(missing(&deleted).len(), 1, "{markdown}");
    }
}

#[test]
fn a_render_call_statement_in_a_markdown_slot_is_reported_at_the_call() {
    let html = "let payload = cx.load_typed::<Data>(issues_key()).await?; html_sync! {<ul>{for issue in &payload.issues {html_sync! {<li>{issue.id}<b>{issue.title.as_str()}</b>{Impact::new(issue.status)}</li>}}}</ul>}.render(cx)";
    let row = r#"{ "- {issue.id} **{issue.title.as_str()}** {Impact::new(issue.status)}\n" }"#;
    let page = |body: &str| {
        let markdown = format!(
            "let payload = cx.load_typed::<Data>(issues_key()).await?; MdRenderSync::render_md(md_sync! {{r###\"\n# Issues\n\n{{for issue in &payload.issues {{\n    {body}\n}}}}\n\"###}}, cx)"
        );
        fixture(html, &markdown).replace("&mut Cx", "&mut proa_core::WebContext")
    };
    // The same template as the loop body's last expression is covered.
    let tail = page(&format!("md_sync! {row}"));
    assert!(lint(&tail).is_empty(), "{:#?}", lint(&tail));

    for (statement, call) in [
        (
            format!("md_sync! {row}.render_md(cx)?;"),
            ".render_md(cx)?".to_owned(),
        ),
        (
            format!("md! {row}.render_md(cx).resolve().await?;"),
            ".render_md(cx).resolve().await?".to_owned(),
        ),
        (
            format!("MdRenderSync::render_md(md_sync! {row}, cx)?;"),
            format!("MdRenderSync::render_md(md_sync! {row}, cx)?"),
        ),
    ] {
        let source = page(&statement);
        let diagnostics = lint(&source);
        assert_eq!(diagnostics.len(), 1, "{statement}: {diagnostics:#?}");
        let diagnostic = &diagnostics[0];
        assert_eq!(diagnostic.code, "render/content-coverage");
        assert_eq!(diagnostic.severity, Severity::Error);
        assert_eq!(
            diagnostic.message,
            "`Product`'s Markdown view does not render 3 contributions from its HTML view"
        );
        // The primary label selects the call to remove, not the template.
        let range = &diagnostic.labels[0].range;
        let selected: String = source
            .lines()
            .nth(range.line - 1)
            .unwrap()
            .chars()
            .skip(range.column - 1)
            .take(range.end_column - range.column)
            .collect();
        assert_eq!(selected, call, "{diagnostic}");
        assert_eq!(
            (diagnostic.line, diagnostic.column),
            (range.line, range.column)
        );
        // One secondary label per HTML contribution the call was meant to render.
        assert_eq!(diagnostic.labels.len(), 4, "{diagnostic}");
        assert!(diagnostic.notes[0].contains("only the last expression of its block"));
        assert_eq!(
            diagnostic.help.as_deref(),
            Some("remove this call and its `;` so the nested template is the last expression of the block")
        );
    }

    // A single affected contribution is named.
    let one = page(&format!("md_sync! {row}.render_md(cx)?;")).replace(
        "<li>{issue.id}<b>{issue.title.as_str()}</b>{Impact::new(issue.status)}</li>",
        "<li>{issue.id}</li>",
    );
    let diagnostics = lint(&one);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    assert_eq!(
        diagnostics[0].message,
        "`Product`'s Markdown view does not render `cx.load_typed::<crate::Data>(crate::issues_key()).issues[].id` from its HTML view"
    );
}

#[test]
fn statement_renders_stay_real_output_outside_markdown_slots() {
    // An imperative loop in the method body writes through `cx` directly.
    let source = fixture(
        "html_sync! {<ul>{for item in self.items {html_sync! {<li>{item.title}</li>}}}</ul>}.render(cx)",
        r#"for item in self.items { md_sync! { "- {item.title}\n" }.render_md(cx)?; } Ok(())"#,
    );
    assert!(lint(&source).is_empty(), "{:?}", lint(&source));
}

#[test]
fn a_missing_child_without_a_markdown_view_says_what_to_do() {
    // `Panel` stands in for an island, a stats card, or any HTML-only child.
    let page = |panel_attr: &str, panel_markdown: &str, page_markdown: &str| {
        format!(
            r####"{IMPORTS}
use rsjs::rsjs;
struct Page {{ title: String }}
struct Panel;
{panel_attr}
impl WebRenderSync for Panel {{ fn render(self, cx: &mut Cx) -> Result {{ html_sync! {{<button on_click={{save()}}>"Save"</button>}}.render(cx) }} }}
{panel_markdown}
impl WebRenderSync for Page {{ fn render(self, cx: &mut Cx) -> Result {{ html_sync! {{<h1>{{self.title}}</h1>{{Panel}}}}.render(cx) }} }}
impl MdRenderSync for Page {{ fn render_md(self, cx: &mut Cx) -> Result {{ {page_markdown} }} }}
"####
        )
    };
    let title_only = r###"md_sync! {"# {self.title}"}.render_md(cx)"###;

    // An island stays required: every island server-renders HTML.
    let island = missing(&page("#[rsjs(component, client)]", "", title_only));
    assert_eq!(island.len(), 1, "{island:#?}");
    assert_eq!(island[0].severity, Severity::Error);
    assert!(island[0].message.contains("does not render `Panel`"));
    assert!(island[0].notes[0].starts_with("`Panel` is an RSJS island."));
    let help = island[0].help.as_deref().unwrap();
    assert!(
        help.starts_with("`Panel` has no Markdown view to render."),
        "{help}"
    );
    assert!(
        help.contains("add the `omit!` below with a reason"),
        "{help}"
    );
    assert_eq!(
        island[0].suggestions[0].replacement,
        "proa_macros::omit!(crate::Panel);"
    );
    // The acknowledgement the help names is accepted.
    let omitted = page(
        "#[rsjs(component, client)]",
        "",
        r###"omit!(Panel, "Browser-only controls"); md_sync! {"# {self.title}"}.render_md(cx)"###,
    );
    assert!(lint(&omitted).is_empty(), "{:?}", lint(&omitted));

    // A plain HTML-only child cannot be rendered in Markdown either.
    let html_only = missing(&page("", "", title_only));
    assert_eq!(html_only.len(), 1, "{html_only:#?}");
    assert!(html_only[0].notes.is_empty(), "{:?}", html_only[0].notes);
    assert_eq!(
        html_only[0].help.as_deref(),
        Some("`Panel` has no Markdown view to render: write the content it shows in this Markdown view, or give `Panel` a Markdown view and render it here")
    );

    // A child that has a Markdown view keeps the direct instruction.
    let panel_markdown = r###"#[proa_macros::content(skip)] impl MdRenderSync for Panel { fn render_md(self, cx: &mut Cx) -> Result { md_sync! {"Save"}.render_md(cx) } }"###;
    for attr in ["", "#[rsjs(component, client)]"] {
        let renderable = missing(&page(attr, panel_markdown, title_only));
        assert_eq!(renderable.len(), 1, "{renderable:#?}");
        assert!(renderable[0].notes.is_empty(), "{:?}", renderable[0].notes);
        assert_eq!(
            renderable[0].help.as_deref(),
            Some("render `Panel` in the Markdown view")
        );
        let rendered = page(
            attr,
            panel_markdown,
            r###"md_sync! {"# {self.title}\n\n{Panel}"}.render_md(cx)"###,
        );
        assert!(lint(&rendered).is_empty(), "{:?}", lint(&rendered));
    }
}

#[test]
fn an_island_with_both_views_is_compared_and_names_the_whole_view_exemption_once() {
    let island = |attr: &str, policy: &str| {
        format!(
            r####"{IMPORTS}
struct StatusPanel {{ label: String }}
{attr}
impl WebRenderSync for StatusPanel {{ fn render(self, cx: &mut Cx) -> Result {{ html_sync! {{<h2>{{self.label}}</h2><button on_click={{save()}}>"Update status"</button><p>"Saving..."</p>}}.render(cx) }} }}
{policy}
impl MdRenderSync for StatusPanel {{ fn render_md(self, cx: &mut Cx) -> Result {{ md_sync! {{"## {{self.label}}"}}.render_md(cx) }} }}
"####
        )
    };
    let diagnostics = missing(&island("#[rsjs(component, client)]", ""));
    assert_eq!(diagnostics.len(), 2, "{diagnostics:#?}");
    assert!(diagnostics
        .iter()
        .all(|diagnostic| diagnostic.severity == Severity::Error));
    assert_eq!(diagnostics[0].notes.len(), 1, "{:?}", diagnostics[0].notes);
    assert!(diagnostics[0].notes[0]
        .contains("`#[proa_macros::content(skip, reason = \"...\")]` on the Markdown impl"));
    assert!(
        diagnostics[1].notes.is_empty(),
        "{:?}",
        diagnostics[1].notes
    );

    // The exemption the note names is accepted, and a plain component gets
    // the same errors without the island note.
    let skipped = island(
        "#[rsjs(component, client)]",
        "#[proa_macros::content(skip, reason = \"Browser controls only\")]",
    );
    assert!(lint(&skipped).is_empty(), "{:?}", lint(&skipped));
    let plain = missing(&island("", ""));
    assert_eq!(plain.len(), 2);
    assert!(plain.iter().all(|diagnostic| diagnostic.notes.is_empty()));
}

/// A slot inside a Markdown code span is literal text, so `{label}` prints
/// its own name and the field never renders. This is a real omission.
#[test]
fn a_local_inside_a_markdown_code_span_does_not_render_its_field() {
    let badge = |markdown: &str| {
        format!(
            r####"{IMPORTS}
struct StatusBadge {{ status: Status }}
impl WebRenderSync for StatusBadge {{
    fn render(self, cx: &mut Cx) -> Result {{
        html_sync! {{<span data-variant={{self.status.as_str()}}>{{self.status.as_str()}}</span>}}.render(cx)
    }}
}}
impl MdRenderSync for StatusBadge {{
    fn render_md(self, cx: &mut Cx) -> Result {{
        let label = self.status.as_str();
        {markdown}
    }}
}}
"####
        )
    };
    let diagnostics = lint(&badge(r###"md_sync! { "`{label}`" }.render_md(cx)"###));
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    let diagnostic = &diagnostics[0];
    assert_eq!(diagnostic.code, "render/content-coverage");
    assert_eq!(diagnostic.severity, Severity::Error);
    assert_eq!(
        diagnostic.message,
        "`StatusBadge`'s Markdown view does not render `self.status` from its HTML view"
    );
    assert_eq!(
        diagnostic.help.as_deref(),
        Some("add `{label}` to the Markdown template; constructing or testing a value does not render it")
    );
    let rendered = badge(r###"md_sync! { "**{label}**" }.render_md(cx)"###);
    assert!(lint(&rendered).is_empty(), "{:?}", lint(&rendered));
}

// The same child can be used from a sync template or lifted into an async one.
// Coverage alone cannot catch an invalid Markdown scope, even if both views agree.
#[test]
fn inline_markdown_rejects_a_known_block_child_at_its_use() {
    let source = r####"
use proa::{MdRender, MdRenderSync, md, md_sync};
struct List<'a>(&'a [String]);
struct Page { rows: Vec<String> }
impl<'a> MdRenderSync for List<'a> {
    fn render_md(self, cx: &mut Cx) -> Result {
        MdRenderSync::render_md(md_sync! { r###"
            {for row in self.0 { md_sync! { "- {row}\n" } }}
            "### }, cx)
    }
}
impl MdRender for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        proa::RenderOutcome::pending(async move {
            let child = List(&self.rows);
            MdRender::render_md(md! { "{proa::to_md_async(child)}" }, cx).await
        })
    }
}
"####;
    let diagnostics = lint(source);
    let found: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.code == "render/markdown-block-in-inline")
        .collect();
    assert_eq!(found.len(), 1, "{diagnostics:#?}");
    let d = found[0];
    assert_eq!(d.severity, Severity::Warning);
    assert!(d.message.contains("List"));
    assert!(source
        .lines()
        .nth(d.line - 1)
        .unwrap()
        .contains("to_md_async(child)"));
    assert!(d.labels.iter().any(|l| !l.primary
        && source
            .lines()
            .nth(l.range.line - 1)
            .unwrap()
            .contains("md_sync! { r###")));
    let valid = source.replace(
        r#""{proa::to_md_async(child)}""#,
        "r#\"\n{proa::to_md_async(child)}\n\"#",
    );
    assert_eq!(code(&lint(&valid), "render/markdown-block-in-inline"), 0);
}

#[test]
fn markdown_scope_check_follows_only_rendered_children_and_inline_slots() {
    let source = r####"
use proa::{MdRenderSync, md_sync};
struct Block;
struct Inline;
struct Page;
impl MdRenderSync for Block {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Details
            "# }.render_md(cx)
    }
}
impl MdRenderSync for Inline {
    fn render_md(self, cx: &mut Cx) -> Result {
        let unused = md_sync! { r#"
            ## Never rendered
            "# };
        md_sync! { r###"one line"### }.render_md(cx)
    }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        let unused = md_sync! { "{Block}" };
        md_sync! { "{Inline}" }.render_md(cx)?;
        md_sync! { r#"
            {Block}
            "# }.render_md(cx)?;
        md_sync! { r#"
            # {Block}

            [{Block}](/details)

            | Title |
            | --- |
            | {Block} |
            "# }.render_md(cx)?;
        md_sync! { r#"{Block}"# }.render_md(cx)
    }
}
"####;
    let diagnostics = lint(source);
    let lines: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.code == "render/markdown-block-in-inline")
        .map(|d| source.lines().nth(d.line - 1).unwrap().trim())
        .collect();
    assert_eq!(
        lines,
        [
            "# {Block}",
            "[{Block}](/details)",
            "| {Block} |",
            r##"md_sync! { r#"{Block}"# }.render_md(cx)"##
        ]
    );
}

#[test]
fn markdown_receivers_distinguish_owned_borrowed_and_mutable_children() {
    let source = r##"
use proa::{MdRenderSync, md_sync};
struct Section;
struct OnlyBorrowed;
struct Wrapper;
struct Page;
impl MdRenderSync for Section {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Details
            "# }.render_md(cx)
    }
}
impl MdRenderSync for &Section {
    fn render_md(self, cx: &mut Cx) -> Result { md_sync! { "ok" }.render_md(cx) }
}
impl MdRenderSync for &mut Section {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Editing
            "# }.render_md(cx)
    }
}
impl<'a> MdRenderSync for &'a OnlyBorrowed {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Preview
            "# }.render_md(cx)
    }
}
impl MdRenderSync for Wrapper {
    fn render_md(self, cx: &mut Cx) -> Result { (&Section).render_md(cx) }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        let child = &Section;
        let ref borrowed = Section;
        let preview = &OnlyBorrowed;
        md_sync! { "{&Section} {child} {borrowed} {Wrapper}" }.render_md(cx)?;
        md_sync! { "{Some(Section).as_ref()}" }.render_md(cx)?;
        let pair = Some((Section, 1));
        if let Some((label, _)) = pair.as_ref() {
            md_sync! { "{label}" }.render_md(cx)?;
        }
        md_sync! { "{Section}" }.render_md(cx)?;
        md_sync! { "{&mut Section}" }.render_md(cx)?;
        md_sync! { "{preview}" }.render_md(cx)?;
        md_sync! { "{&OnlyBorrowed}" }.render_md(cx)
    }
}
"##;
    let ds = lint(source);
    let messages: Vec<_> = ds
        .iter()
        .filter(|d| d.code == "render/markdown-block-in-inline")
        .map(|d| (d.line, d.message.split('`').nth(1).unwrap()))
        .collect();
    let line = |s: &str| source.lines().position(|l| l.contains(s)).unwrap() + 1;
    assert_eq!(
        messages,
        [
            (line("{Section}"), "crate::Section"),
            (line("{&mut Section}"), "&mut crate::Section"),
            (line("{preview}"), "&crate::OnlyBorrowed"),
            (line("{&OnlyBorrowed}"), "&crate::OnlyBorrowed"),
        ]
    );
}

#[test]
fn markdown_helpers_do_not_inherit_the_scope_of_their_inputs() {
    let source = r##"
use proa::{MdRenderSync, md_sync};
struct Section;
struct Wrapper;
struct Page;
fn label<T>(_: T) -> &'static str { "ok" }
impl Section {
    fn as_str(&self) -> &'static str { "ok" }
}
impl MdRenderSync for Section {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Section
            "# }.render_md(cx)
    }
}
impl MdRenderSync for Wrapper {
    fn render_md(self, cx: &mut Cx) -> Result {
        label(Section).render_md(cx)
    }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        let block = md_sync! { r#"
            ## Discarded
            "# };
        let child = label(block);
        let unused = md_sync! { "{Section}" };
        md_sync! { "{Section.as_str()}" }.render_md(cx)?;
        md_sync! { "{child} {label(Section)} {label(unused)} {Wrapper}" }.render_md(cx)
    }
}
"##;
    let diagnostics = lint(source);
    assert_eq!(
        code(&diagnostics, "render/markdown-block-in-inline"),
        0,
        "{diagnostics:#?}"
    );
    let direct = source.replace("{label(Section)}", "{Section}");
    assert_eq!(code(&lint(&direct), "render/markdown-block-in-inline"), 1);
}

#[test]
fn markdown_bindings_follow_borrowed_struct_and_tuple_patterns() {
    let source = r##"
use proa::{MdRenderSync, md_sync};
#[derive(Clone, Copy)]
struct Section;
struct Parts { section: Section }
struct Page;
impl MdRenderSync for Section {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Details
            "# }.render_md(cx)
    }
}
impl MdRenderSync for &Section {
    fn render_md(self, cx: &mut Cx) -> Result { md_sync! { "ok" }.render_md(cx) }
}
impl MdRenderSync for &mut Section {
    fn render_md(self, cx: &mut Cx) -> Result { md_sync! { "ok" }.render_md(cx) }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        let parts = &Parts { section: Section };
        let Parts { section: a } = parts;
        let Parts { section: b } = &mut Parts { section: Section };
        let pair = (Section, 1);
        let (from_block, _) = { &pair };
        let (from_branch, _) = if self.short { &pair } else { &pair };
        md_sync! { "{from_block} {from_branch}" }.render_md(cx)?;
        let (c, _) = &(Section, 1);
        let (d, _) = &mut (Section, 1);
        let &(e, _) = &(Section, 1);
        md_sync! { "{a} {b} {c} {d}" }.render_md(cx)?;
        md_sync! { "{parts.section}" }.render_md(cx)?;
        md_sync! { "{e}" }.render_md(cx)
    }
}
"##;
    let ds = lint(source);
    let lines: Vec<_> = ds
        .iter()
        .filter(|d| d.code == "render/markdown-block-in-inline")
        .map(|d| source.lines().nth(d.line - 1).unwrap().trim())
        .collect();
    assert_eq!(
        lines,
        [
            r#"md_sync! { "{parts.section}" }.render_md(cx)?;"#,
            r#"md_sync! { "{e}" }.render_md(cx)"#
        ]
    );
}

#[test]
fn markdown_wrapper_method_can_borrow_a_child_implicitly() {
    let source = r##"
use proa::{MdRenderSync, md_sync};
struct Section;
struct Wrapper;
struct Page;
impl MdRenderSync for &Section {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Details
            "# }.render_md(cx)
    }
}
impl MdRenderSync for Wrapper {
    fn render_md(self, cx: &mut Cx) -> Result { Section.render_md(cx) }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { "{Wrapper}" }.render_md(cx)
    }
}
"##;
    for ty in ["&Section", "&mut Section"] {
        let borrowed = source.replace("for &Section", &format!("for {ty}"));
        let ds = lint(&borrowed);
        assert_eq!(code(&ds, "render/markdown-block-in-inline"), 1, "{ds:#?}");
    }
    let owned = format!(
        r#"{source}
impl MdRenderSync for Section {{
    fn render_md(self, cx: &mut Cx) -> Result {{ md_sync! {{ "ok" }}.render_md(cx) }}
}}"#
    );
    assert_eq!(code(&lint(&owned), "render/markdown-block-in-inline"), 0);
}

#[test]
fn markdown_projections_drop_nested_receiver_assumptions() {
    let source = r##"
use proa::{MdRenderSync, md_sync};
#[derive(Clone, Copy)]
struct Section;
#[derive(Clone)]
struct Parts { section: Section }
struct Page;
impl MdRenderSync for &Section {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Details
            "# }.render_md(cx)
    }
}
impl MdRenderSync for Section {
    fn render_md(self, cx: &mut Cx) -> Result { md_sync! { "ok" }.render_md(cx) }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        let parts = &Parts { section: Section };
        let Parts { section } = parts.clone();
        let (other, _) = (&(Section, 1)).clone();
        let (&owned, _) = &(&Section, 1);
        md_sync! { "{section} {other} {owned}" }.render_md(cx)
    }
}
"##;
    let ds = lint(source);
    assert_eq!(code(&ds, "render/markdown-block-in-inline"), 0, "{ds:#?}");
}

#[test]
fn markdown_scope_check_uses_resolved_types_across_modules() {
    let files = [
        (
            "src/lib.rs",
            "mod block; mod inline; mod wrapper; mod page;",
        ),
        (
            "src/block.rs",
            r##"
            use proa::{md_sync, MdRenderSync};
            pub struct Body;
            impl MdRenderSync for Body {
                fn render_md(self, cx: &mut Cx) -> Result {
                    md_sync! { r#"
                        # Details
                        "# }.render_md(cx)
                }
            }
        "##,
        ),
        (
            "src/inline.rs",
            r#"
            use proa::{md_sync, MdRenderSync};
            pub struct Body;
            impl MdRenderSync for Body {
                fn render_md(self, cx: &mut Cx) -> Result {
                    md_sync! { "details" }.render_md(cx)
                }
            }
        "#,
        ),
        (
            "src/wrapper.rs",
            r#"
            use proa::MdRenderSync;
            use crate::block::Body;
            pub struct Section;
            impl MdRenderSync for Section {
                fn render_md(self, cx: &mut Cx) -> Result { Body.render_md(cx) }
            }
        "#,
        ),
        (
            "src/page.rs",
            r#"
            use proa::{md_sync, MdRenderSync};
            use crate::wrapper::Section;
            use crate::inline::Body;
            struct Page;
            impl MdRenderSync for Page {
                fn render_md(self, cx: &mut Cx) -> Result {
                    md_sync! { "{Body} {Section}" }.render_md(cx)
                }
            }
        "#,
        ),
    ];
    for changed in ["src/page.rs", "src/block.rs", "src/wrapper.rs"] {
        let ds = multi(&files, &[changed]);
        assert_eq!(code(&ds, "render/markdown-block-in-inline"), 1, "{ds:#?}");
        let d = ds
            .iter()
            .find(|d| d.code == "render/markdown-block-in-inline")
            .unwrap();
        assert!(d.message.contains("crate::wrapper::Section"));
        assert!(d.labels[2].range.path.ends_with("src/wrapper.rs"));
        assert!(d.path.ends_with("src/page.rs"));
        assert!(d.labels[1].range.path.ends_with("src/block.rs"));
    }
    assert!(multi(&files, &["src/inline.rs"]).is_empty());
}

#[test]
fn markdown_scope_preserves_locals_and_reports_the_innermost_slot_once() {
    let source = r##"
use proa::{md_sync, MdRenderSync};
struct Block;
struct Wrapper;
struct Page;
impl MdRenderSync for Block {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Section
            "# }.render_md(cx)
    }
}
impl MdRenderSync for Wrapper {
    fn render_md(self, cx: &mut Cx) -> Result { Block.render_md(cx) }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        let local = md_sync! { r#"
            # Main
            "# };
        md_sync! { "{local}" }.render_md(cx)?;
        let label = md_sync! { "{Wrapper}" };
        md_sync! { "**{label}**" }.render_md(cx)
    }
}
"##;
    let ds = lint(source);
    let slots: Vec<_> = ds
        .iter()
        .filter(|d| d.code == "render/markdown-block-in-inline")
        .map(|d| source.lines().nth(d.line - 1).unwrap().trim())
        .collect();
    assert_eq!(
        slots,
        [
            r#"md_sync! { "{local}" }.render_md(cx)?;"#,
            r#"let label = md_sync! { "{Wrapper}" };"#
        ]
    );
    let reused = source.replace(
        r#"md_sync! { "**{label}**" }.render_md(cx)"#,
        r#"if self.bold { md_sync! { "**{label}**" }.render_md(cx) }
            else { md_sync! { "{label}" }.render_md(cx) }"#,
    );
    assert_eq!(code(&lint(&reused), "render/markdown-block-in-inline"), 2);
    let early = source.replace(
        "{ Block.render_md(cx) }",
        "{ if short { return Ok(()); } Block.render_md(cx) }",
    );
    assert_eq!(code(&lint(&early), "render/markdown-block-in-inline"), 1);
    for fallback in ["Ok(())", r#"md_sync! { "none" }.render_md(cx)"#] {
        let guard =
            format!("let Some(x) = self.x else {{ return {fallback}; }}; Block.render_md(cx)");
        let guarded = source.replace("Block.render_md(cx)", &guard);
        let ds = lint(&guarded);
        let d = ds
            .iter()
            .find(|d| d.code == "render/markdown-block-in-inline" && d.message.contains("Wrapper"))
            .unwrap();
        assert_eq!(d.severity, Severity::Info);
    }
    // A break can bypass the delegated child without leaving the function.
    for guard in [
        "let Some(x) = self.x else { break 'body Ok(()); };",
        "let row; row = match self.x { Some(x) => x, None => break 'body Ok(()) };",
        "let Some(x) = self.x else { break 'body Err(error()); };",
    ] {
        let guarded = source.replace(
            "Block.render_md(cx)",
            &format!("'body: {{ {guard} Block.render_md(cx) }}"),
        );
        let ds = lint(&guarded);
        assert!(
            ds.iter()
                .any(|d| d.code == "render/markdown-block-in-inline"
                    && d.message.contains("Wrapper")
                    && d.severity == Severity::Info),
            "{guard}: {ds:#?}"
        );
    }
    let error_only = source.replace(
        "Block.render_md(cx)",
        "let Some(x) = self.x else { return Err(error()); }; Block.render_md(cx)",
    );
    let ds = lint(&error_only);
    assert!(
        ds.iter()
            .any(|d| d.code == "render/markdown-block-in-inline"
                && d.message.contains("Wrapper")
                && d.severity == Severity::Warning),
        "{ds:#?}"
    );
    let early_argument = source
        .replace("struct Block;", "struct Block(String);")
        .replace(
            "Block.render_md(cx)",
            "Block(match self.title { Some(t) => t, None => return Ok(()) }).render_md(cx)",
        );
    let ds = lint(&early_argument);
    assert!(
        !ds.iter()
            .any(|d| d.code == "render/markdown-block-in-inline"
                && d.message.contains("Wrapper")
                && d.severity == Severity::Warning),
        "{ds:#?}"
    );
    let cycle = source.replace("{ Block.render_md(cx) }", "{ Wrapper.render_md(cx) }");
    assert_eq!(code(&lint(&cycle), "render/markdown-block-in-inline"), 1);
}

#[test]
fn markdown_scope_does_not_deny_a_possible_inline_branch_or_ambiguous_impl() {
    let source = r##"
use proa::{md_sync, MdRenderSync, MdRender};
struct Label { compact: bool }
struct Page;
impl MdRenderSync for Label {
    fn render_md(self, cx: &mut Cx) -> Result {
        if self.compact {
            md_sync! { "short" }.render_md(cx)
        } else {
            md_sync! { r#"
                ## Long
                "# }.render_md(cx)
        }
    }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { "{Label { compact: true }}" }.render_md(cx)
    }
}
"##;
    let ds = lint(source);
    let d = ds
        .iter()
        .find(|d| d.code == "render/markdown-block-in-inline")
        .unwrap();
    assert_eq!(d.severity, Severity::Info);
    let early = source.replace(
        r#"md_sync! { "short" }.render_md(cx)
        } else {"#,
        r#"return md_sync! { "short" }.render_md(cx);
        } {"#,
    );
    let all_blocks = source.replace(r#""short""#, "r#\"\nshort\n\"#");
    let labelled = source.replace(
        r#"if self.compact {
            md_sync! { "short" }.render_md(cx)
        } else {"#,
        r#"'label: {
            if self.compact { break 'label Ok(()); }"#,
    );
    for (case, severity) in [
        (early, Severity::Info),
        (labelled, Severity::Info),
        (all_blocks, Severity::Warning),
    ] {
        let ds = lint(&case);
        assert!(
            ds.iter()
                .any(|d| d.code == "render/markdown-block-in-inline" && d.severity == severity),
            "{ds:#?}"
        );
    }
    let ambiguous = format!("{source}impl MdRender for Label {{fn render_md(self, cx:&mut Cx) -> Result {{ opaque(cx) }} }}");
    assert_eq!(
        code(&lint(&ambiguous), "render/markdown-block-in-inline"),
        0
    );
}

#[test]
fn markdown_scope_does_not_guess_the_active_build_configuration() {
    let source = r##"
use proa::{md_sync, MdRenderSync};
struct Label;
struct Page;
impl MdRenderSync for Label {
    fn render_md(self, cx: &mut Cx) -> Result {
        BODY
    }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        PARENT
    }
}
"##;
    let simple = r#"md_sync! { "{Label}" }.render_md(cx)"#;
    let block = "md_sync! { r#\"\n## Full\n\"# }";
    let full = format!("{block}.render_md(cx)");
    for (body, parent) in [
        (
            format!(
                r#"#[cfg(feature="full")] {{ {full}?; }}
            #[cfg(not(feature="full"))] {{ md_sync! {{ "brief" }}.render_md(cx)?; }} Ok(())"#
            ),
            simple.to_owned(),
        ),
        (
            format!(r#"#[cfg_attr(feature="compact", cfg(any()))] {{ {full}?; }} Ok(())"#),
            simple.to_owned(),
        ),
        (
            full.clone(),
            format!(
                r#"#[cfg(not(feature="full"))] let child = "inline";
            #[cfg(feature="full")] let child = {block};
            md_sync! {{ "{{child}}" }}.render_md(cx)"#
            ),
        ),
        (
            full.clone(),
            format!(r#"#[cfg(feature="full")] {{ {simple}?; }} Ok(())"#),
        ),
        (
            full.clone(),
            r####"md_sync! { r###"
            {for row in &self.rows {
                #[cfg(not(feature = "full"))]
                let child = "brief";
                #[cfg(feature = "full")]
                let child = Label;
                md_sync! { "- {row} {child}\n" }
            }}
            "### }.render_md(cx)"####
                .to_owned(),
        ),
    ] {
        let case = source.replace("BODY", &body).replace("PARENT", &parent);
        let ds = lint(&case);
        assert_eq!(
            code(&ds, "render/markdown-block-in-inline"),
            1,
            "{case}: {ds:#?}"
        );
        assert!(
            ds.iter().any(
                |d| d.code == "render/markdown-block-in-inline" && d.severity == Severity::Info
            ),
            "{case}: {ds:#?}"
        );
    }
}

#[test]
fn markdown_scope_preserves_uncertainty_for_conditional_imports_only() {
    let source = r##"
use proa::{md_sync, MdRenderSync};
mod brief {
    use proa::{md_sync, MdRenderSync};
    pub struct Body;
    impl MdRenderSync for Body {
        fn render_md(self, cx:&mut Cx) -> Result { md_sync! {"short"}.render_md(cx) }
    }
}
mod full {
    use proa::{md_sync, MdRenderSync};
    pub struct Body;
    impl MdRenderSync for Body {
        fn render_md(self, cx:&mut Cx) -> Result {
            md_sync! {r#"
                ## Title
                "#
            }.render_md(cx)
        }
    }
}
IMPORTS
struct Page;
impl MdRenderSync for Page {
    fn render_md(self,cx:&mut Cx) -> Result {
        md_sync! { "{Section}" }.render_md(cx)?;
        md_sync! { "{crate::full::Body}" }.render_md(cx)
    }
}
"##;
    let imports = r#"#[cfg(not(feature="full"))] use crate::brief::Body as Section;
        #[cfg(feature="full")] use crate::full::Body as Section;"#;
    let reexport = format!(
        "mod selected {{ {} }} use crate::selected::Section;",
        imports.replace("use crate", "pub use crate")
    );
    for uses in [imports, &reexport] {
        let ds = lint(&source.replace("IMPORTS", uses));
        let levels: Vec<_> = ds
            .iter()
            .filter(|d| d.code == "render/markdown-block-in-inline")
            .map(|d| d.severity)
            .collect();
        assert_eq!(
            levels,
            [Severity::Info, Severity::Warning],
            "{uses}: {ds:#?}"
        );
    }
    // A local item is in scope for the entire block, even before its
    // declaration. Outside that block the module import is still active.
    for inner in [
        r#"use crate::brief::Body as Section; md_sync! { "{Section}" }.render_md(cx)?;"#,
        r#"{ md_sync! { "{Section}" }.render_md(cx)?; use crate::brief::Body as Section; }"#,
        r##"md_sync! { r#"{if ready { use crate::brief::Body as Section; md_sync! { "{Section}" } }}"# }.render_md(cx)?;"##,
    ] {
        let case = source
            .replace("IMPORTS", "use crate::full::Body as Section;")
            .replace(r#"md_sync! { "{Section}" }.render_md(cx)?;"#, inner);
        let ds = lint(&case);
        assert_eq!(
            code(&ds, "render/markdown-block-in-inline"),
            1,
            "{case}: {ds:#?}"
        );
        assert!(
            ds.iter()
                .any(|d| d.severity == Severity::Warning && d.message.contains("full::Body")),
            "{ds:#?}"
        );
    }
    let scoped = source
        .replace("IMPORTS", "use crate::full::Body as Section;")
        .replace(
            r#"md_sync! { "{Section}" }.render_md(cx)?;"#,
            "{ use crate::brief::Body as Section; }",
        )
        .replace("{crate::full::Body}", "{Section}");
    assert_eq!(code(&lint(&scoped), "render/markdown-block-in-inline"), 1);
}

#[test]
fn markdown_scope_optional_locals_distinguish_possible_and_definite_blocks() {
    let source = r##"
use proa::{md_sync, MdRenderSync};
struct Block;
struct Page { compact: bool }
impl MdRenderSync for Block {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Full
            "# }.render_md(cx)
    }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        let block = CHILD;
        let child = if self.compact { FIRST } else { SECOND };
        md_sync! { "{child}" }.render_md(cx)
    }
}
"##;
    for child in ["Block", "md_sync! { r#\"\n## Details\n\"# }"] {
        let picked = source.replace("CHILD", child).replace(
            "let child = if self.compact { FIRST } else { SECOND };",
            "let child = 'pick: { if self.compact { break 'pick None; } Some(block) };",
        );
        let ds = lint(&picked);
        assert!(
            ds.iter().any(
                |d| d.code == "render/markdown-block-in-inline" && d.severity == Severity::Info
            ),
            "{ds:#?}"
        );
        let opaque = picked.replace(
            "if self.compact { break 'pick None; }",
            "none_if!('pick, self.compact);",
        );
        let ds = lint(&opaque);
        assert!(
            ds.iter().any(
                |d| d.code == "render/markdown-block-in-inline" && d.severity == Severity::Info
            ),
            "{ds:#?}"
        );
        for (binding, slot) in [
            ("let child = &mut Some(block); if self.compact { *child = None; }", "*child"),
            ("let parts = &mut Parts { section: Some(block) }; if self.compact { parts.section = None; }", "parts.section"),
            ("let parts = &mut (Some(block),); if self.compact { parts.0 = None; }", "parts.0"),
            ("let ref mut child = Some(block); if self.compact { *child = None; }", "*child"),
            ("let mut child = Some(block); if self.compact { child = None; }", "child"),
            ("let mut parts = Parts { section: Some(block) }; if self.compact { parts.section = None; }", "parts.section"),
            ("let mut parts = (Some(block),); if self.compact { parts.0 = None; }", "parts.0"),
        ] {
            let reassigned = source
                .replace("struct Block;", "struct Block; struct Parts<T> { section: Option<T> }")
                .replace("CHILD", child)
                .replace("let child = if self.compact { FIRST } else { SECOND };", binding)
                .replace("{child}", &format!("{{{slot}}}"));
            let ds = lint(&reassigned);
            assert!(ds.iter().any(|d| d.code == "render/markdown-block-in-inline" && d.severity == Severity::Info), "{binding}: {ds:#?}");
        }
        for (first, second, severity) in [
            ("None", "Some(block)", Severity::Info),
            ("Some(block)", "None", Severity::Info),
            ("Some(block)", "Some(block)", Severity::Warning),
        ] {
            let case = source
                .replace("CHILD", child)
                .replace("FIRST", first)
                .replace("SECOND", second);
            let ds = lint(&case);
            let slots: Vec<_> = ds
                .iter()
                .filter(|d| d.code == "render/markdown-block-in-inline")
                .collect();
            assert_eq!(slots.len(), 1, "{case}: {ds:#?}");
            assert_eq!(slots[0].severity, severity, "{case}: {ds:#?}");
        }
    }
}

#[test]
fn markdown_scope_does_not_select_a_specialized_impl_for_unknown_arguments() {
    let source = r##"
use proa::{md_sync, MdRenderSync};
struct Section<T>(T);
struct Wrapper;
struct Page;
impl MdRenderSync for Section<u8> {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Full
            "# }.render_md(cx)
    }
}
impl<T> MdRenderSync for &Section<T> {
    fn render_md(self, cx: &mut Cx) -> Result { md_sync! { "brief" }.render_md(cx) }
}
impl MdRenderSync for Wrapper {
    fn render_md(self, cx: &mut Cx) -> Result { Section("ok").render_md(cx) }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result { md_sync! { "{Wrapper}" }.render_md(cx) }
}
"##;
    let defaulted = source
        .replace("Section<T>(T)", "Section<T = u8>(T)")
        .replace("Section<u8>", "Section");
    let sized = source
        .replace("Section<T>(T)", "Section<const N: usize>([u8; N])")
        .replace("Section<u8>", "Section<1>")
        .replace("impl<T>", "impl<const T: usize>")
        .replace("Section(\"ok\")", "Section([1, 2])");
    for case in [source, &defaulted, &sized] {
        let ds = lint(case);
        assert_eq!(
            code(&ds, "render/markdown-block-in-inline"),
            0,
            "{case}: {ds:#?}"
        );
    }
}

#[test]
fn markdown_tuple_slots_do_not_change_content_coverage_for_opaque_projections() {
    // The two views may choose the same field through different syntax.
    // Retaining just one symbol would drop the other branch or lose its guard.
    for (left, right) in [
        ("self.title", "self.abbr"),
        ("self.abbr", "self.title"),
        ("self.title", r#""""#),
        (r#""""#, "self.title"),
    ] {
        let html = format!("html_sync! {{{{if self.short {{ html_sync! {{{{{left}}}}} }} else {{ html_sync! {{{{{right}}}}} }} }}}}.render(cx)");
        for binding in [
            "let (title, _) = PAIR;",
            "let pair = PAIR; let title = pair.0;",
        ] {
            let pair = format!("if self.short {{ ({left}, 1) }} else {{ ({right}, 2) }}");
            let md = format!(
                r#"{} md_sync! {{ "{{title}}" }}.render_md(cx)"#,
                binding.replace("PAIR", &pair)
            );
            let source = fixture(&html, &md).replace(
                "title: String",
                "title: &'static str, abbr: &'static str, short: bool",
            );
            let ds = lint(&source);
            assert_eq!(code(&ds, "render/content-coverage"), 0, "{md}: {ds:#?}");
            assert_eq!(
                code(&ds, "render/content-coverage-unchecked"),
                1,
                "{md}: {ds:#?}"
            );
        }
    }
}

const MARKDOWN_SLOT: &str = r###"
use proa::{md_sync, MdRenderSync};
struct Heading;
struct Details;
struct Page;
impl MdRenderSync for Heading {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            # Overview
            "# }.render_md(cx)
    }
}
impl MdRenderSync for Details {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"
            ## Details
            "# }.render_md(cx)
    }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        let block = md_sync! { r#"
            ## Details
            "# };
        md_sync! { r##"{CHOICE}"## }.render_md(cx)
    }
}
"###;

#[test]
fn markdown_scope_checks_tuple_members_independently_of_optional_siblings() {
    let optional = "if self.full { Some(Details) } else { None }";
    for (slot, definite, notes) in [
        ("(Heading, OPT)", "Heading", 1),
        ("({ let pair = (Heading, OPT); pair })", "Heading", 1),
        (
            "if a { (Heading, OPT) } else { (Heading, OPT) }",
            "Heading",
            1,
        ),
        (
            "if a { (Heading, OPT) } else { (Heading, None) }",
            "Heading",
            1,
        ),
        ("if a { (Some(Heading), OPT) } else { (None, OPT) }", "", 2),
        ("(OPT, Heading)", "Heading", 1),
        ("((OPT, short), (Heading, short))", "Heading", 1),
        ("(OPT, Details)", "Details", 0),
        ("(Details, OPT)", "Details", 0),
        ("(OPT, block)", "this template", 1),
        ("(block, OPT)", "this template", 1),
        (
            "(OPT, if self.header { Some(Heading) } else { None })",
            "",
            2,
        ),
        (
            "if self.header { Some((Heading, OPT)) } else { None }",
            "",
            2,
        ),
    ] {
        let slot = slot.replace("OPT", optional);
        for local in [false, true] {
            let case = if local {
                MARKDOWN_SLOT.replace("CHOICE", "pair").replace(
                    "md_sync! { r##",
                    &format!("let pair = {slot}; md_sync! {{ r##"),
                )
            } else {
                MARKDOWN_SLOT.replace("CHOICE", &slot)
            };
            let ds = lint(&case);
            let slots: Vec<_> = ds
                .iter()
                .filter(|d| d.code == "render/markdown-block-in-inline")
                .collect();
            assert_eq!(
                slots.len(),
                notes + usize::from(!definite.is_empty()),
                "{case}: {ds:#?}"
            );
            assert_eq!(
                slots
                    .iter()
                    .filter(|d| d.severity == Severity::Info)
                    .count(),
                notes,
                "{case}: {ds:#?}"
            );
            if !definite.is_empty() {
                assert!(
                    slots
                        .iter()
                        .any(|d| d.severity == Severity::Warning && d.message.contains(definite)),
                    "{case}: {ds:#?}"
                );
            }
        }
    }
    let mutated = MARKDOWN_SLOT
        .replace("CHOICE", "if bold { pair } else { pair }")
        .replace(
            "md_sync! { r##",
            r#"let mut pair = ("brief", Some(Details));
                if compact { pair.1 = None; }
                md_sync! { r##"#,
        );
    let ds = lint(&mutated);
    assert!(
        ds.iter()
            .any(|d| d.code == "render/markdown-block-in-inline"
                && d.message.contains("Details")
                && d.severity == Severity::Info),
        "{ds:#?}"
    );
    for (binding, expected) in [
        (
            "let mut pair = Some((Heading, Details)); if compact { pair = None; }",
            0,
        ),
        (
            "let mut pair = (Heading, Some(Details)); if compact { pair.1 = None; }",
            1,
        ),
    ] {
        let case = MARKDOWN_SLOT
            .replace("CHOICE", "pair")
            .replace("md_sync! { r##", &format!("{binding} md_sync! {{ r##"));
        let ds = lint(&case);
        assert_eq!(
            ds.iter()
                .filter(|d| d.code == "render/markdown-block-in-inline"
                    && d.severity == Severity::Warning)
                .count(),
            expected,
            "{case}: {ds:#?}"
        );
    }
}

#[test]
fn markdown_scope_resolves_all_candidates_in_one_slot_before_deciding_severity() {
    let source = MARKDOWN_SLOT;
    for slot in ["self.full.then(|| Heading)", "self.title.map(|t| Heading)"] {
        let ds = lint(&source.replace("CHOICE", slot));
        assert!(
            !ds.iter()
                .any(|d| d.code == "render/markdown-block-in-inline"
                    && d.severity == Severity::Warning),
            "{slot}: {ds:#?}"
        );
    }
    for nested in [
        r#"{for row in &self.rows { md_sync! { "- {row}\n" } }}"#,
        "{if self.full { Heading }}",
    ] {
        let case = source
            .replace("CHOICE", "block")
            .replace("## Details", nested);
        let ds = lint(&case);
        assert_eq!(
            code(&ds, "render/markdown-block-in-inline"),
            1,
            "{nested}: {ds:#?}"
        );
        assert!(
            ds.iter()
                .any(|d| d.message.starts_with("this template") && d.severity == Severity::Warning),
            "{nested}: {ds:#?}"
        );
    }
    for (choice, count, severity) in [
        (
            "if a { Heading } else if b { Heading } else { Heading }",
            1,
            Severity::Warning,
        ),
        ("if a { Heading } else { Details }", 2, Severity::Warning),
        ("if a { block } else { Details }", 2, Severity::Warning),
        ("if a { Details } else { block }", 2, Severity::Warning),
        (
            "if a { Heading } else if b { Details } else { short }",
            2,
            Severity::Info,
        ),
        ("if a { block } else { short }", 1, Severity::Info),
    ] {
        let ds = lint(&source.replace("CHOICE", choice));
        let slots: Vec<_> = ds
            .iter()
            .filter(|d| d.code == "render/markdown-block-in-inline")
            .collect();
        assert_eq!(slots.len(), count, "{choice}: {ds:#?}");
        assert!(
            slots.iter().all(|d| d.severity == severity),
            "{choice}: {ds:#?}"
        );
    }
}

#[test]
fn markdown_scope_checks_exits_in_order_and_both_inline_branch_orders() {
    let page = r##"
use proa::{md_sync, MdRenderSync};
struct Block;
struct Page;
impl MdRenderSync for Block {
    fn render_md(self, cx: &mut Cx) -> Result {
        BODY
    }
}
impl MdRenderSync for Page {
    fn render_md(self, cx: &mut Cx) -> Result {
        md_sync! { r#"{SLOT}"# }.render_md(cx)
    }
}
"##;
    let template = "md_sync! { r#\"\n## Title\n\"# }.render_md(cx)";
    let check = |body: &str| lint(&page.replace("BODY", body).replace("SLOT", "Block"));
    let fallback = check(&format!(
        "let Some(x) = self.x else {{ return Ok(()); }}; {template}"
    ));
    assert!(fallback
        .iter()
        .any(|d| d.code == "render/markdown-block-in-inline" && d.severity == Severity::Info));
    // Match remains opaque to the coverage analyzer. Never turn a mixed
    // provider into a denied warning by assuming its arms are sequential.
    let mixed = check(&format!(
        "match self.mode {{ Short => Ok(()), Long => {template} }}"
    ));
    assert_eq!(code(&mixed, "render/markdown-block-in-inline"), 0);
    for (yes, no) in [
        (format!("{template}?;"), "break 'body;".to_string()),
        ("break 'body;".to_string(), format!("{template}?;")),
    ] {
        let body = format!("'body: {{ if full {{ {yes} }} else {{ {no} }} {template}?; }} Ok(())");
        let ds = check(&body);
        assert!(
            ds.iter().any(
                |d| d.code == "render/markdown-block-in-inline" && d.severity == Severity::Info
            ),
            "{body}: {ds:#?}"
        );
    }
    for guard in [
        "match self.mode { Short => return Ok(()), Long => {} }",
        "let title = match self.title { Some(t) => t, None => return Ok(()) };",
        "for row in load_rows() { if row.short { return Ok(()); } }",
        "let _v = vec![0; unwrap_or_return!(self.x)];",
        "let _m = matches!(self.x, Some(x) if accept_or_return!(x));",
        "return_if_empty!(self.rows);",
        "let _x = 'found: { break 'found match self.x { Some(n) => n, None => return Ok(()) }; };",
        "let _x = loop { break match self.x { Some(n) => n, None => return Ok(()) }; };",
        "let _x = loop { break unwrap_or_return!(self.x); };",
        "if bad { return Err(error_or_return_ok!(self.x)); }",
        "match self.mode { Short => return_ok!(), Long => {} }",
        "for row in load_rows() { return_if_empty!(row); }",
        "let mut row; row = match first() { Some(r) => r, None => return Ok(()) };",
        "if (match self.row { Some(row) => row.ok, None => return Ok(()) }) {}",
        "if is_ready_or_return!(self.row) {}",
        "let _row = first_or_return!(self.rows);",
        r#"let _s = format!("{}", match self.x { Some(x) => x, None => return Ok(()) });"#,
        r#"let _s = format!("{}", unwrap_or_return!(self.x));"#,
        r#"assert!(ok_or_return!(self.x));"#,
        "'rows: for row in &self.rows { if row.short { return Ok(()); } }",
    ] {
        let ds = check(&format!("{guard} {template}"));
        assert!(
            ds.iter().any(
                |d| d.code == "render/markdown-block-in-inline" && d.severity == Severity::Info
            ),
            "{guard}: {ds:#?}"
        );
    }
    for body in [
        format!("{template}?; match self.mode {{ Short => return Ok(()), Long => {{}} }} Ok(())"),
        format!("{template}?; Ok(())"),
        format!("{template}?; if done {{ return Ok(()); }} Ok(())"),
        format!("let _n = 1; return {template};"),
        format!("if empty {{ return Err(error); }} {template}"),
        format!("let Some(x) = self.x else {{ return Err(error); }}; {template}"),
        format!("match self.mode {{ Short => return Err(error), Long => {{}} }} {template}"),
        format!("'rows: for row in load_rows() {{ if row.last {{ break 'rows; }} }} {template}"),
        format!("if empty {{ return {template}; }} {template}"),
        format!("let Some(x) = self.x else {{ return {template}; }}; {template}"),
        format!("for row in &self.rows {{ if row.hidden {{ continue; }} break; }} {template}"),
        format!("'rows: for row in &self.rows {{ if row.last {{ break 'rows; }} }} {template}"),
        format!("'skip: {{ if short {{ break 'skip; }} }} {template}"),
        format!("let _v = vec![0; 3]; {template}"),
        format!("let _m = matches!(self.x, Some(x) if x > 0); {template}"),
        format!("assert!(ready); {template}"),
        format!(r#"let _s = format!("{{}}", self.x); {template}"#),
        format!(r#"{{ {template}?; tracing::debug!("done"); }} Ok(())"#),
        format!(
            r#"if full {{ {template}?; tracing::debug!("done"); }} else {{ {template}?; }} Ok(())"#
        ),
        format!("let _ = {template}?; return_if_empty!(self.rows); Ok(())"),
    ] {
        for (slot, severity) in [
            ("Block", Severity::Warning),
            (
                r#"if ready { md_sync! { "x" } } else { Block }"#,
                Severity::Info,
            ),
            (
                r#"if ready { Block } else { md_sync! { "x" } }"#,
                Severity::Info,
            ),
            ("for row in &self.rows { Block }", Severity::Info),
        ] {
            let ds = lint(&page.replace("BODY", &body).replace("SLOT", slot));
            assert!(
                ds.iter()
                    .any(|d| d.code == "render/markdown-block-in-inline" && d.severity == severity),
                "{body} {slot}: {ds:#?}"
            );
        }
    }
}
