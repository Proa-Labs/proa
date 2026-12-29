// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use proa_core::render_to_string;
use proa_macros::{md, md_sync};
fn r(node: impl proa_core::Render) -> String {
    render_to_string(node)
}
#[test]
fn template_static_only() {
    let out = r(md_sync!("# Hello World\n\nSome body.\n"));
    assert_eq!(out, "# Hello World\n\nSome body.\n");
}
#[test]
fn template_leading_newline_stripped() {
    let out = r(md_sync!(
        "
# Title
"
    ));
    assert_eq!(out, "# Title\n");
}

#[test]
fn raw_template_is_the_canonical_document_form() {
    let title = "Markdown rendering";
    let body = "Typed body";
    let out = r(md_sync! { r###"
        # {title}

        {body}
        "###
    });

    assert_eq!(out, "# Markdown rendering\n\nTyped body\n\n");
}

#[test]
fn raw_template_preserves_braces_in_fenced_code() {
    let title = "Example";
    let out = r(md_sync! { r###"
        # {title}

        ```rust
        struct Card { title: &'static str }

        md_sync! { r#"{literal}"# }
        ```

        After `{inline}`.
        "###
    });

    assert_eq!(
        out,
        r##"# Example

```rust
struct Card { title: &'static str }

md_sync! { r#"{literal}"# }
```

After `{inline}`.

"##
    );
}

#[test]
fn raw_template_preserves_braces_in_tilde_fences() {
    let value = "rendered";
    let out = r(md_sync! { r###"
        Before {value}.

        ~~~rust
        Thing { field: value }
        ~~~

        After {value}.
        "###
    });

    assert_eq!(
        out,
        "Before rendered.\n\n~~~rust\nThing { field: value }\n~~~\n\nAfter rendered.\n\n"
    );
}

#[test]
fn raw_template_composes_control_flow_without_escaped_newlines() {
    let items = ["alpha", "beta"];
    let out = r(md_sync! { r###"
        ## Items

        {for item in items {
            md_sync! { "- {item}\n" }
        }}
        "###
    });

    assert_eq!(out, "## Items\n\n- alpha\n- beta\n\n");
}
#[test]
fn template_interpolation() {
    let name = "Rust";
    let out = r(md_sync!("Hello {name}!"));
    assert_eq!(out, "Hello Rust!");
}

#[test]
fn control_flow_is_rust_and_markdown_re_enters_through_nested_templates() {
    for enabled in [false, true] {
        let items = [2, 5];
        let output = r(md_sync! { r###"
            {if true {
                md_sync! { r#"
                    {if enabled { "visible" } else { "hidden" }}
                    {for item in items { md_sync! { "({item})" } }}
                "# }
            }}
            "###
        });
        let expected = if enabled {
            "visible\n(2)(5)\n\n"
        } else {
            "hidden\n(2)(5)\n\n"
        };
        assert_eq!(output, expected);
    }
}

#[test]
fn whitespace_inside_a_slot_is_rust_layout() {
    let value = "a*b";
    let compact = r(md_sync!("{if true { md_sync! { \"{value}\\n\" } }}"));
    let spread = r(md_sync!("{if true {\n    md_sync! { \"{value}\\n\" }\n}}"));
    let tabbed = r(md_sync!("{if true {\t\n\tmd_sync! { \"{value}\\n\" }\n}}"));
    assert_eq!(compact, "a\\*b\n");
    assert_eq!(spread, compact);
    assert_eq!(tabbed, compact);
}

#[test]
fn markdown_quotes_and_escaped_braces_are_literal_content() {
    assert_eq!(
        r(md_sync! { r###"A 6" screen: {{ and }}."### }),
        "A 6\" screen: { and }."
    );
    assert_eq!(
        r(md_sync! { r###"{if true { md_sync! { r#"Use {{value}}."# } }}"### }),
        "Use {value}."
    );
    assert_eq!(
        r(md_sync! { r###"{if true { md_sync! { "closing }}" } }}"### }),
        "closing }"
    );
    assert_eq!(
        r(md_sync! { r###"{if false { "hidden" }} visible }}"### }),
        " visible }"
    );
    assert_eq!(
        r(md_sync! { r###"{if true { md_sync! { r#"A 6" screen."# } }}"### }),
        "A 6\" screen."
    );
}

#[test]
fn inline_control_does_not_capture_following_escaped_markdown() {
    for show in [false, true] {
        let output = r(md_sync!(
            "start{if show { md_sync! { \" visible\" } }}end {{tail}}"
        ));
        assert_eq!(
            output,
            if show {
                "start visibleend {tail}"
            } else {
                "startend {tail}"
            }
        );
    }
}

#[test]
fn prose_starting_with_control_words_is_text_at_every_depth() {
    let label = "a*b";
    let top = r(md_sync! { r###"
        if enabled {label}.
        for guests in rooms {label}.
        "###
    });
    assert_eq!(top, "if enabled a\\*b.\nfor guests in rooms a\\*b.\n\n");
    let nested = r(md_sync! { r###"
        {if true {
            md_sync! { r#"
                if you prefer {label}.
                for example {label}.
            "# }
        }}
        "###
    });
    assert_eq!(nested, "if you prefer a\\*b.\nfor example a\\*b.\n\n");
}

#[test]
fn string_tails_render_as_escaped_text_and_templates_render_markup() {
    let escaped = r(md_sync! { r###"{if true { "**loud**" }}"### });
    assert_eq!(escaped, "\\*\\*loud\\*\\*");
    let markup = r(md_sync! { r###"{if true { md_sync! { "**loud**" } }}"### });
    assert_eq!(markup, "**loud**");
}

#[test]
fn match_arms_render_their_tails() {
    let render = |count: usize| {
        r(md_sync! { r###"
            {match count {
                0 => md_sync! { "_none_" },
                1 => "one",
                _ => md_sync! { "**{count}**" },
            }}
            "###
        })
    };
    assert_eq!(render(0), "_none_\n\n");
    assert_eq!(render(1), "one\n\n");
    assert_eq!(render(7), "**7**\n\n");
}

#[test]
fn multiple_fragments_compose_in_one_template_tail() {
    let groups = [["a", "b"], ["c", "d"]];
    let output = r(md_sync! { r###"
        {for (index, group) in groups.iter().enumerate() {
            md_sync! { r#"{if index > 0 { md_sync! { "\n" } }}{for item in group { md_sync! { "{item}\n" } }}"# }
        }}
        "###
    });
    assert_eq!(output, "a\nb\n\nc\nd\n\n");
}

#[test]
fn rust_literals_comments_and_block_conditions_keep_their_delimiters() {
    assert_eq!(
        r(md_sync! { r###"{'}' as u32} {'{' as u32} {/* } */ 17}"### }),
        "125 123 17"
    );
    let value = r#"a " } b"#;
    assert_eq!(
        r(md_sync! { r###"{if value == r#"a " } b"# { "matched" } else { "miss" }}"### }),
        "matched"
    );
    assert_eq!(
        r(md_sync! { r###"{if { true } { "matched" } else { "miss" }}"### }),
        "matched"
    );
}

#[test]
fn nested_template_literals_keep_code_spans_and_relative_layout() {
    let output = r(md_sync! { r###"
        {if true {
            md_sync! { r#"
                `first
                second`
            "# }
        }}
        "###
    });
    assert_eq!(output, "`first\nsecond`\n\n");
}

#[test]
fn control_headers_support_if_let_and_multiline_rust_whitespace() {
    let value = Some("a*b");
    assert_eq!(
        r(md_sync! { r###"{if let Some(label) = value { label } else { "missing" }}"### }),
        "a\\*b"
    );
    assert_eq!(
        r(md_sync! { r###"{for item in
        [2, 3] { md_sync! { "({item})" } }}"### }),
        "(2)(3)\n\n"
    );
}

#[test]
fn named_arguments_seed_conditions_and_iterators() {
    let values = [2, 4];
    let output = r(md_sync! { r###"
        {if show {
            for item in items { md_sync! { "({item})" } }
        }}
        "###, show = true, items = &values
    });
    assert_eq!(output, "(2)(4)\n\n");
}
#[test]
fn template_field_access() {
    struct Data {
        title: &'static str,
        count: u32,
    }
    let data = Data {
        title: "Page",
        count: 42,
    };
    let out = r(md_sync!("# {data.title} ({data.count})"));
    assert_eq!(out, "# Page (42)");
}
#[test]
fn template_for_loop() {
    let items = ["alpha", "beta", "gamma"];
    let out = r(md_sync!(
        "
{for item in items.iter() { md_sync! { \"- {item}\\n\" } }}
"
    ));
    assert_eq!(out, "- alpha\n- beta\n- gamma\n\n");
}
#[test]
fn template_if_else() {
    let x = 5;
    let out = r(md_sync!(
        "{if x > 0 { \"positive\" } else { \"negative\" }}"
    ));
    assert_eq!(out, "positive");
    let y = -1;
    let out2 = r(md_sync!(
        "{if y > 0 { \"positive\" } else { \"negative\" }}"
    ));
    assert_eq!(out2, "negative");
}
#[test]
fn template_if_without_else() {
    let show = true;
    let out = r(md_sync!("start{if show { md_sync! { \" visible\" } }}end"));
    assert_eq!(out, "start visibleend");
}
#[test]
fn template_escaped_braces() {
    let out = r(md_sync!("Use {{expr}} for interpolation"));
    assert_eq!(out, "Use {expr} for interpolation");
}
#[test]
fn template_unicode() {
    let title = "Malibu";
    let out = r(md_sync!("# {title} — Beach House · 5 reviews"));
    assert_eq!(out, "# Malibu — Beach House · 5 reviews");
}
#[test]
fn template_nested_for() {
    let groups: Vec<(&str, Vec<&str>)> = vec![
        ("Fruits", vec!["apple", "banana"]),
        ("Vegs", vec!["carrot"]),
    ];
    let out = r(md_sync! { r###"
        {for (name, items) in groups.iter() {
            md_sync! { r#"
        ## {name}
        {for item in items.iter() { md_sync! { "- {item}\n" } }}"# }
        }}
        "###
    });
    assert_eq!(out, "## Fruits\n- apple\n- banana\n\n## Vegs\n- carrot\n\n");
}
#[test]
fn template_dedents_layout_indentation() {
    struct Product {
        title: &'static str,
        description: &'static str,
    }
    let product = Product {
        title: "Trail Runner",
        description: "Light and fast",
    };
    // Template aligned with the surrounding code, closing quote on its own line.
    let out = r(md_sync! { "
        ## {product.title}

        {product.description}
        "
    });
    assert_eq!(out, "## Trail Runner\n\nLight and fast\n");
}

#[test]
fn template_dedent_matches_flush_left_output() {
    let title = "Report";
    let aligned = r(md_sync! { "
        # {title}

        Body.
        "
    });
    let flush = r(md_sync!(
        "
# {title}

Body.
"
    ));
    assert_eq!(aligned, flush);
}

#[test]
fn template_dedent_preserves_relative_indentation() {
    let items = ["alpha", "beta"];
    let out = r(md_sync! { "
        # Nested

        - top
          - {items[0]}
          - {items[1]}
        "
    });
    assert_eq!(out, "# Nested\n\n- top\n  - alpha\n  - beta\n");
}

#[test]
fn template_dedent_keeps_deeper_indentation_as_content() {
    // Only the common prefix is layout; the extra four spaces stay an
    // indented code block.
    let out = r(md_sync! { "
        Paragraph.

            code_line();
        "
    });
    assert_eq!(out, "Paragraph.\n\n    code_line();\n");
}

#[test]
fn template_dedent_applies_inside_control_flow() {
    let items = ["alpha", "beta"];
    let out = r(md_sync! { "
        # Items

        {for item in items.iter() { md_sync! { \"- {item}\\n\" } }}
        "
    });
    // The newline after `}}` is part of the template, as in `template_nested_for`.
    assert_eq!(out, "# Items\n\n- alpha\n- beta\n\n");
}

#[test]
fn product_branches_render_dynamic_values_and_nested_loops() {
    struct Product {
        name: &'static str,
        price_label: &'static str,
        stock: u32,
        reviews: Vec<&'static str>,
    }
    impl Product {
        fn markdown(&self) -> String {
            r(md_sync! { r###"
                ## {&self.name}

                **{&self.price_label}**

                {if self.stock > 0 {
                    md_sync! { "Only {self.stock} left" }
                } else {
                    md_sync! { "**Sold out**" }
                }}

                ### Reviews

                {if self.reviews.is_empty() {
                    md_sync! { "_No reviews yet_" }
                } else {
                    for review in self.reviews.iter() {
                        md_sync! { "- {review}\n" }
                    }
                }}
                "###
            })
        }
    }
    let mut product = Product {
        name: "[untrusted]",
        price_label: "$17",
        stock: 3,
        reviews: vec!["*first*", "second"],
    };
    let output = product.markdown();
    assert!(output.starts_with("## \\[untrusted\\]\n\n**$17**\n\nOnly 3 left\n"));
    assert!(output.contains("\n- \\*first\\*\n- second\n"));
    assert!(!output.contains("    "));
    product.stock = 0;
    product.reviews.clear();
    let output = product.markdown();
    assert!(!output.contains("Only "));
    assert!(output.contains("\n**Sold out**\n"));
    assert!(output.contains("\n_No reviews yet_\n"));
    assert!(!output.contains("\n- "));
}

#[test]
fn nested_templates_preserve_nested_lists_indented_code_and_fenced_code() {
    let show = true;
    let child = "a*b";
    let output = r(md_sync! { r###"
        {if show {
            md_sync! { r#"
                - parent
                  - {child}

                    code_line();

                ```rust
                for item in items {
                    println!("{item}");
                }
                ```
            "# }
        }}
        "###
    });
    assert_eq!(output, "- parent\n  - a\\*b\n\n    code_line();\n\n```rust\nfor item in items {\n    println!(\"{item}\");\n}\n```\n\n");
}

#[test]
fn template_dedent_ignores_blank_line_whitespace() {
    let out = r(md_sync! { "
            # Title
        \u{20}
            Body.
        "
    });
    assert_eq!(out, "# Title\n\nBody.\n");
}

#[test]
fn template_single_line_keeps_leading_whitespace() {
    // No opening newline means no layout to strip.
    let out = r(md_sync!("    indented content"));
    assert_eq!(out, "    indented content");
}

#[test]
fn template_mixed_tabs_and_spaces_are_left_alone() {
    let out = r(md_sync!(
        "
\t# Tabbed
    # Spaced
"
    ));
    assert_eq!(out, "\t# Tabbed\n    # Spaced\n");
}

#[test]
fn multiline_raw_strings_dedent_source_indentation() {
    let out = r(md_sync! {
        r"---
        title: Markdown rendering
        description: Render typed Rust values to Markdown.
        ---"
    });

    assert_eq!(
        out,
        "---\ntitle: Markdown rendering\ndescription: Render typed Rust values to Markdown.\n---\n\n"
    );
}

#[test]
fn multiline_raw_strings_preserve_relative_indentation() {
    let out = r(md_sync! {
        r"## Features

        - Fast
          - No runtime parsing
        - Typed"
    });

    assert_eq!(
        out,
        "## Features\n\n- Fast\n  - No runtime parsing\n- Typed\n\n"
    );
}

#[test]
fn escaped_newlines_preserve_intentional_indentation() {
    let out = r(md_sync! { "Paragraph\n    indented code" });

    assert_eq!(out, "Paragraph\n    indented code");
}

struct DelayedMd(&'static str);

impl<Loader: ::proa_core::DataLoader, B: proa_core::WriteBuf> proa_core::MdRender<Loader, B>
    for DelayedMd
{
    fn render_md(
        self,
        cx: &mut proa_core::WebContext<Loader, B>,
    ) -> proa_core::RenderOutcome<
        impl core::future::Future<Output = Result<(), proa_core::WriteError>>,
    > {
        proa_core::RenderOutcome::Pending(async move {
            tokio::task::yield_now().await;
            cx.write_md_text(self.0)
        })
    }
}

struct SyncOnlyMd(&'static str);

impl<Loader: ::proa_core::DataLoader, B: proa_core::WriteBuf> proa_core::MdRenderSync<Loader, B>
    for SyncOnlyMd
{
    fn render_md(
        self,
        cx: &mut proa_core::WebContext<Loader, B>,
    ) -> Result<(), proa_core::WriteError> {
        cx.write_md_text(self.0)
    }
}

#[tokio::test]
async fn async_md_composes_async_and_immediate_children() {
    let count = 3u32;
    let out = proa_core::render_md_to_string_async(md! { r###"
        Result: {DelayedMd("ready")} ({count})
        "###
    })
    .await;

    assert_eq!(out, "Result: ready (3)\n\n");
}

#[tokio::test]
async fn async_md_accepts_explicitly_lifted_sync_children() {
    let out = proa_core::render_md_to_string_async(md! {
        r#"Wrapped: {proa_core::to_md_async(SyncOnlyMd("sync"))}"#
    })
    .await;

    assert_eq!(out, "Wrapped: sync");
}

#[tokio::test]
async fn async_md_supports_template_control_flow() {
    let items = ["alpha".to_owned(), "beta".to_owned()];
    let show_footer = true;
    let out = proa_core::render_md_to_string_async(md!("
{for item in items.iter() { md_sync! { \"- {item}\\n\" } }}
{if show_footer { md! { \"Done\" } }}
"))
    .await;

    assert_eq!(out, "- alpha\n- beta\n\nDone\n");
}

#[tokio::test]
async fn async_nested_conditions_await_children_and_keep_following_prose() {
    let values = [0, 1, 2];
    let out = proa_core::render_md_to_string_async(md! { r###"
        {for value in values {
            md! { r#"
                {if value == 0 { DelayedMd("zero") } else if value == 1 { DelayedMd("one") } else { DelayedMd("other") }}

                elsewhere
            "# }
        }}
        "###
    })
    .await;
    assert_eq!(
        out,
        "zero\n\nelsewhere\n\none\n\nelsewhere\n\nother\n\nelsewhere\n\n"
    );
}

#[test]
fn nested_template_fences_and_inline_code_keep_unbalanced_literal_braces() {
    let show = true;
    let output = r(md_sync! { r###"
        {if show {
            md_sync! { r#"
                Literal `{` and `}`.

                ~~~rust
                if unclosed {
                    "unclosed quote
                ~~~
            "# }
        }}
        "###
    });
    assert_eq!(
        output,
        "Literal `{` and `}`.\n\n~~~rust\nif unclosed {\n    \"unclosed quote\n~~~\n\n"
    );
}

#[tokio::test]
async fn async_md_bridges_to_async_web_rendering() {
    let out = proa_core::render_to_string_async(md!("# {DelayedMd(\"Async title\")}\n")).await;

    assert_eq!(out, "# Async title\n");
}

#[tokio::test]
async fn async_md_composes_pending_children_inline() {
    let out = proa_core::render_md_to_string_async(md! { r#"Before {DelayedMd("after")}"# }).await;

    assert_eq!(out, "Before after");
}

#[test]
fn md_renders_via_web_render() {
    use proa_core::{WebContext, WebRenderSync, WriteBuf};
    struct Page {
        title: &'static str,
    }
    impl<L: ::proa_core::DataLoader, B: WriteBuf> WebRenderSync<L, B> for Page {
        fn render(self, cx: &mut WebContext<L, B>) -> Result<(), proa_core::WriteError> {
            md_sync! { "# {self.title}\n" }.render(cx)
        }
    }
    let out = render_to_string(Page { title: "Hello" });
    assert_eq!(out, "# Hello\n");
}
#[test]
fn dual_trait_component() {
    use proa_core::render::MdRenderSync;
    use proa_core::{WebContext, WebRenderSync, WriteBuf};
    use proa_macros::html_sync;
    struct Card {
        title: &'static str,
        body: &'static str,
    }
    impl<L: ::proa_core::DataLoader, B: WriteBuf> WebRenderSync<L, B> for Card {
        fn render(self, cx: &mut WebContext<L, B>) -> Result<(), proa_core::WriteError> {
            html_sync! {
                <div data-card>
                    <h2>{self.title}</h2>
                    <p>{self.body}</p>
                </div>
            }
            .render(cx)
        }
    }
    impl<Loader: ::proa_core::DataLoader, B: WriteBuf> MdRenderSync<Loader, B> for Card {
        fn render_md(self, cx: &mut WebContext<Loader, B>) -> Result<(), proa_core::WriteError> {
            md_sync! { r#"
                ## {self.title}

                {self.body}
                "#
            }
            .render_md(cx)?;
            Ok(())
        }
    }
    let html_out = render_to_string(Card {
        title: "Hello",
        body: "World",
    });
    assert!(html_out.contains("<h2>"));
    assert!(html_out.contains("Hello"));
    let mut buf = Vec::new();
    {
        let mut cx = WebContext::with_buffer(&mut buf);
        Card {
            title: "Hello",
            body: "World",
        }
        .render_md(&mut cx)
        .unwrap();
    }
    let md_out = String::from_utf8(buf).unwrap();
    assert_eq!(md_out, "## Hello\n\nWorld\n\n");
}
#[test]
fn md_composes_md_render_children() {
    use proa_core::render::MdRenderSync;
    use proa_core::{WebContext, WebRenderSync, WriteBuf};
    use proa_macros::html_sync;
    struct Card {
        title: &'static str,
        body: &'static str,
    }
    impl<L: ::proa_core::DataLoader, B: WriteBuf> WebRenderSync<L, B> for Card {
        fn render(self, cx: &mut WebContext<L, B>) -> Result<(), proa_core::WriteError> {
            html_sync! {
                <div data-card>
                    <h2>{self.title}</h2>
                    <p>{self.body}</p>
                </div>
            }
            .render(cx)
        }
    }
    impl<Loader: ::proa_core::DataLoader, B: WriteBuf> MdRenderSync<Loader, B> for Card {
        fn render_md(self, cx: &mut WebContext<Loader, B>) -> Result<(), proa_core::WriteError> {
            md_sync! { r#"
                ## {self.title}

                {self.body}
                "#
            }
            .render_md(cx)?;
            Ok(())
        }
    }
    struct Page {
        featured: Card,
        nearby: Vec<Card>,
    }
    impl<Loader: ::proa_core::DataLoader, B: WriteBuf> MdRenderSync<Loader, B> for Page {
        fn render_md(self, cx: &mut WebContext<Loader, B>) -> Result<(), proa_core::WriteError> {
            md_sync! { r#"
                # Featured

                {self.featured}

                # Nearby

                {for card in self.nearby { card }}
                "#
            }
            .render_md(cx)?;
            Ok(())
        }
    }
    let page = Page {
        featured: Card {
            title: "Beach House",
            body: "Ocean view",
        },
        nearby: vec![
            Card {
                title: "Mountain Cabin",
                body: "Forest trails",
            },
            Card {
                title: "City Loft",
                body: "Downtown",
            },
        ],
    };
    let mut buf = Vec::new();
    {
        let mut cx = WebContext::with_buffer(&mut buf);
        page.render_md(&mut cx).unwrap();
    }
    let out = String::from_utf8(buf).unwrap();
    assert!(out.contains("# Featured"), "out: {out}");
    assert!(out.contains("## Beach House"), "out: {out}");
    assert!(out.contains("Ocean view"), "out: {out}");
    assert!(out.contains("# Nearby"), "out: {out}");
    assert!(out.contains("## Mountain Cabin"), "out: {out}");
    assert!(out.contains("## City Loft"), "out: {out}");
    assert!(out.contains("Downtown"), "out: {out}");
}

#[test]
fn markdown_bridges_typed_html_with_normal_escaping() {
    use proa_core::WebContext;
    use proa_core::{MdRenderSync, WriteBuf};
    use proa_macros::html_sync;

    struct Callout<'a> {
        label: &'a str,
    }

    impl<Loader: ::proa_core::DataLoader, B: WriteBuf> MdRenderSync<Loader, B> for Callout<'_> {
        fn render_md(self, cx: &mut WebContext<Loader, B>) -> Result<(), proa_core::WriteError> {
            md_sync! { "Before\n\n" }.render_md(cx)?;
            cx.render_html_in_md(html_sync! {
                <strong>{self.label}</strong>
            })?;
            md_sync! { "\n\nAfter" }.render_md(cx)
        }
    }

    let mut buf = Vec::new();
    Callout { label: "<typed>" }
        .render_md(&mut WebContext::with_buffer(&mut buf))
        .unwrap();

    assert_eq!(
        String::from_utf8(buf).unwrap(),
        "Before\n\n<strong>&lt;typed&gt;</strong>\nAfter"
    );
}

#[test]
fn md_render_with_chained_bump_writer() {
    use proa_core::render::MdRenderSync;
    use proa_core::WebContext;
    use proa_core::{ChainedBumpWriter, WriteBuf};
    struct Article {
        title: &'static str,
        body: &'static str,
    }
    impl<Loader: ::proa_core::DataLoader, B: WriteBuf> MdRenderSync<Loader, B> for Article {
        fn render_md(self, cx: &mut WebContext<Loader, B>) -> Result<(), proa_core::WriteError> {
            md_sync! { r#"
                # {self.title}

                {self.body}
                "#
            }
            .render_md(cx)?;
            Ok(())
        }
    }
    let mut buf = ChainedBumpWriter::<16>::new();
    {
        let mut cx = WebContext::with_buffer(&mut buf);
        Article {
            title: "Hello",
            body: "World",
        }
        .render_md(&mut cx)
        .unwrap();
    }
    let out = String::from_utf8(buf.to_vec()).unwrap();
    assert_eq!(out, "# Hello\n\nWorld\n\n");
    assert!(buf.page_count() >= 1);
}
#[test]
fn md_render_chained_bump_large_output() {
    use proa_core::render::MdRenderSync;
    use proa_core::WebContext;
    use proa_core::{ChainedBumpWriter, WriteBuf};
    struct Listing {
        items: Vec<&'static str>,
    }
    impl<Loader: ::proa_core::DataLoader, B: WriteBuf> MdRenderSync<Loader, B> for Listing {
        fn render_md(self, cx: &mut WebContext<Loader, B>) -> Result<(), proa_core::WriteError> {
            md_sync! { r#"
                # Items

                {for item in self.items.iter() { md_sync! { "- {item}\n" } }}
                "#
            }
            .render_md(cx)?;
            Ok(())
        }
    }
    let listing = Listing {
        items: vec!["alpha", "beta", "gamma", "delta", "epsilon"],
    };
    let mut buf = ChainedBumpWriter::<32>::new();
    {
        let mut cx = WebContext::with_buffer(&mut buf);
        listing.render_md(&mut cx).unwrap();
    }
    let out = String::from_utf8(buf.to_vec()).unwrap();
    assert_eq!(
        out,
        "# Items\n\n- alpha\n- beta\n- gamma\n- delta\n- epsilon\n\n"
    );
    assert!(
        buf.page_count() >= 2,
        "expected multi-page chain, got {} pages",
        buf.page_count()
    );
}

#[test]
fn template_named_args_bind_field_access() {
    struct Stats {
        min: u32,
        max: u32,
    }
    let stats = Stats { min: 12, max: 95 };
    let count = 40u32;
    let out = r(md_sync! { r###"
        | Points | Min (ms) | Max (ms) |
        | --- | --- | --- |
        | {count} | {min} | {max} |
        "###,
        min = stats.min,
        max = stats.max,
    });
    assert_eq!(
        out,
        "| Points | Min (ms) | Max (ms) |\n| --- | --- | --- |\n| 40 | 12 | 95 |\n\n"
    );
}

#[test]
fn template_named_arg_can_be_reused_when_copy() {
    let out = r(md_sync! { r###"
        {value} and {value}
        "###,
        value = 2 + 3
    });
    assert_eq!(out, "5 and 5\n\n");
}

#[test]
fn template_named_arg_shadows_like_named_local() {
    let value = "local";
    let _ = value;
    let out = r(md_sync! { r###"
        {value}
        "###,
        value = "named"
    });
    assert_eq!(out, "named\n\n");
}

#[tokio::test]
async fn async_template_supports_named_args() {
    struct Stats {
        median: u32,
    }
    let stats = Stats { median: 7 };
    let out = proa_core::render_md_to_string_async(md! { r###"
        Median: {median}
        "###,
        median = stats.median,
    })
    .await;
    assert_eq!(out, "Median: 7\n\n");
}

#[test]
fn template_spaced_placeholder_renders_like_bare() {
    let title = "Spaced";
    let out = r(md_sync! { r###"
        # { title }
        "###
    });
    assert_eq!(out, "# Spaced\n\n");
}

#[test]
fn markdown_link_and_image_destinations_preserve_urls_and_allow_cx_url() {
    use proa_core::render::MdRenderSync;
    use proa_core::{BasePath, PublicAssetUrls, WebContext};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    let mut cx = WebContext::new();
    cx.request_mut()
        .set_base_path(BasePath::new("/apps/demo").unwrap());
    cx.request_mut()
        .set_public_asset_urls(Some(PublicAssetUrls::new(BTreeMap::from([(
            "images/brand.svg".to_string(),
            Arc::from("/apps/demo/_proa/immutable/images/brand.0dd0d0d7.svg"),
        )]))));

    let label = "Brand_Logo.svg";
    let evil = "javascript:alert(1)";
    let with_parens = "/docs/rust_(lang)/v1.0";
    md_sync! { r###"
        ![{label}]({cx.url("public/images/brand.svg")})

        [Docs]({cx.url(with_parens)})

        [Blocked]({evil})
        "###
    }
    .render_md(&mut cx)
    .unwrap();

    let out = cx.into_output().into_string();
    assert_eq!(
        out,
        "![Brand\\_Logo\\.svg](/apps/demo/_proa/immutable/images/brand.0dd0d0d7.svg)\n\n\
         [Docs](/apps/demo/docs/rust_\\(lang\\)/v1.0)\n\n\
         [Blocked]()\n\n"
    );

    // Inline templates also apply URL-destination escaping and support cx.url(...).
    let mut inline_cx = WebContext::new();
    inline_cx
        .request_mut()
        .set_public_asset_urls(Some(PublicAssetUrls::new(BTreeMap::from([(
            "images/brand.svg".to_string(),
            Arc::from("/_proa/immutable/images/brand.0dd0d0d7.svg"),
        )]))));
    md_sync! { "![Brand]({inline_cx.url(\"public/images/brand.svg\")})" }
        .render_md(&mut inline_cx)
        .unwrap();
    assert_eq!(
        inline_cx.into_output().into_string(),
        "![Brand](/_proa/immutable/images/brand.0dd0d0d7.svg)"
    );
}

#[tokio::test]
async fn async_markdown_allows_cx_url_in_destinations() {
    use proa_core::render::MdRender;
    use proa_core::{PublicAssetUrls, WebContext};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    let mut cx = WebContext::new();
    cx.request_mut()
        .set_public_asset_urls(Some(PublicAssetUrls::new(BTreeMap::from([(
            "images/brand.svg".to_string(),
            Arc::from("/_proa/immutable/images/brand.0dd0d0d7.svg"),
        )]))));
    md! { r###"
        ![Brand]({cx.url("public/images/brand.svg")})
        "###
    }
    .render_md(&mut cx)
    .resolve()
    .await
    .unwrap();
    assert_eq!(
        cx.into_output().into_string(),
        "![Brand](/_proa/immutable/images/brand.0dd0d0d7.svg)\n\n"
    );
}

#[test]
fn markdown_url_slots_encode_html_and_preserve_fallible_url_arguments() {
    use proa_core::{MdRenderSync, WebContext, WriteError};

    struct UrlResolver;
    impl UrlResolver {
        fn url(&self, path: &'static str) -> &'static str {
            path
        }
    }

    fn lookup() -> Result<&'static str, WriteError> {
        Ok("/docs/a_b.md")
    }

    fn build_fragment(resolver: &UrlResolver) -> impl MdRenderSync + '_ {
        md_sync! { "[Open]({resolver.url(lookup()?)})" }
    }

    let resolver = UrlResolver;
    let mut cx = WebContext::new();
    build_fragment(&resolver).render_md(&mut cx).unwrap();
    assert_eq!(cx.into_output().into_string(), "[Open](/docs/a_b.md)");

    let hostile = "/ok<script>alert`1`</script>";
    let mut safe_cx = WebContext::new();
    md_sync! { "[Open]({hostile}) and [Angle](<{hostile}>)" }
        .render_md(&mut safe_cx)
        .unwrap();
    assert_eq!(
        safe_cx.into_output().into_string(),
        "[Open](/ok%3Cscript%3Ealert%601%60%3C/script%3E) and [Angle](</ok%3Cscript%3Ealert%601%60%3C/script%3E>)"
    );
}

#[test]
fn markdown_url_calls_with_temporary_arguments_stay_in_the_render_closure() {
    use proa_core::{BasePath, MdRenderSync, WebContext};

    // A temporary argument cannot be hoisted: the `AppUrl` borrows it, so the
    // call must run inside the render closure where the temporary lives for
    // the whole statement.
    let base = BasePath::new("/apps").unwrap();
    let mut cx = WebContext::new();
    md_sync! { "[Intro]({base.url(String::from(\"/docs/intro_page\").as_str())})" }
        .render_md(&mut cx)
        .unwrap();
    assert_eq!(
        cx.into_output().into_string(),
        "[Intro](/apps/docs/intro_page)"
    );

    // Field places are still hoisted, so the render context can resolve them.
    struct Link {
        path: &'static str,
    }
    let link = Link { path: "/docs/a_b" };
    let mut cx = WebContext::new();
    md_sync! { "[Docs]({cx.url(link.path)})" }
        .render_md(&mut cx)
        .unwrap();
    assert_eq!(cx.into_output().into_string(), "[Docs](/docs/a_b)");
}

#[test]
fn markdown_issue_rows_can_resolve_each_record_before_rendering() {
    use proa_core::{BasePath, MdRenderSync, WebContext, WriteError};

    fn write_rows(cx: &mut WebContext, items: &[(&str, &str)]) -> Result<(), WriteError> {
        for &(id, title) in items {
            let href = cx.url("/issues").segment(id)?;
            md_sync! { "- [{title}]({href})\n" }.render_md(cx)?;
        }
        Ok(())
    }

    let mut cx = WebContext::new();
    cx.request_mut()
        .set_base_path(BasePath::new("/tracker").unwrap());
    write_rows(&mut cx, &[]).unwrap();
    write_rows(&mut cx, &[("42", "One"), ("a/b", "Two")]).unwrap();
    assert!(write_rows(&mut cx, &[("..", "Invalid")]).is_err());
    assert_eq!(
        cx.into_output().into_string(),
        "- [One](/tracker/issues/42)\n- [Two](/tracker/issues/a%2Fb)\n"
    );
}

#[test]
fn markdown_loop_resolves_the_base_once_and_encodes_each_record() {
    use proa_core::{BasePath, MdRenderSync, WebContext, WriteError};

    struct Issue<'a> {
        id: &'a str,
        title: &'a str,
    }

    fn write_rows(cx: &mut WebContext, items: &[Issue<'_>]) -> Result<(), WriteError> {
        let issues = cx.url("/issues");
        md_sync! { r###"
            {for item in items {
                let href = issues.clone().segment(item.id)?;
                md_sync! { "- [{item.title}]({href})\n" }
            }}
            "###
        }
        .render_md(cx)
    }

    for mount in ["", "/tracker"] {
        let mut cx = WebContext::new();
        cx.request_mut()
            .set_base_path(BasePath::new(mount).unwrap());
        write_rows(&mut cx, &[]).unwrap();
        write_rows(
            &mut cx,
            &[
                Issue {
                    id: "42",
                    title: "One",
                },
                Issue {
                    id: "a/b",
                    title: "Two",
                },
            ],
        )
        .unwrap();
        assert!(write_rows(
            &mut cx,
            &[Issue {
                id: "..",
                title: "Invalid"
            }]
        )
        .is_err());
        assert_eq!(
            cx.into_output().into_string(),
            format!("- [One]({mount}/issues/42)\n- [Two]({mount}/issues/a%2Fb)\n\n")
        );
    }
}
