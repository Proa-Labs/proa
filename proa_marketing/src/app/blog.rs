// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::{cmp::Reverse, sync::LazyLock};

use axum::Router;
use jiff::civil::Date;
use proa_core::{
    ComponentRole, DataLoader, MdRenderSync, StaticRaw, WebContext, WebRenderSync, WriteBuf,
    WriteError,
};
use proa_docs::{DocPage, Docs};
use proa_framework_axum::PageRoutes;
use proa_macros::{html_sync, md_sync};

use super::{
    collection::{Collection, CompiledPage},
    document::PageMeta,
};
use crate::{
    components::{
        brand::ProaLogoMark,
        docs::{ArticleOutline, DocsArticleActions},
    },
    data::{routes, site},
    utils::document::Url,
};

pub(crate) const LABEL: &str = "Blog";
const TITLE: &str = const_format::concatcp!(site::NAME, " ", LABEL);
const INTRO: &str = "Release notes and engineering stories from the team building Proa.";
const ALL_POSTS: &str = "All posts";
const INDEX: PageMeta = PageMeta {
    title: TITLE,
    description: INTRO,
    path: routes::BLOG,
};
static BLOG: Collection = Collection::new(proa_docs::include_docs!("blog"));

pub(crate) fn docs() -> &'static Docs {
    BLOG.published()
}

struct Post {
    page: &'static DocPage,
    author: &'static str,
    date: &'static str,
    display_date: String,
    category: Option<&'static str>,
    cover_title: Option<&'static str>,
    terminal_cover: bool,
}

// The compiler checks the required fields and retains the authored frontmatter
// in the Markdown export. Prepare post metadata once for both HTML views.
static POSTS: LazyLock<Vec<Post>> = LazyLock::new(|| {
    let mut posts: Vec<_> = docs()
        .pages
        .iter()
        .map(|page| {
            let field = |name| {
                page.markdown
                    .lines()
                    .skip(1)
                    .take_while(|line| *line != "---")
                    .filter_map(|line| line.split_once(':'))
                    .find(|(key, _)| key.trim() == name)
                    .map(|(_, value)| value.trim().trim_matches(['"', '\'']))
            };
            let date = field("date").expect("blog date validated at build time");
            Post {
                page,
                author: field("author").expect("blog author validated at build time"),
                date,
                display_date: date.parse::<Date>().map_or_else(
                    |_| date.to_owned(),
                    |date| date.strftime("%B %-d, %Y").to_string(),
                ),
                category: field("category").filter(|value| !value.is_empty()),
                cover_title: field("cover_title").filter(|value| !value.is_empty()),
                terminal_cover: field("cover") == Some("site-terminal"),
            }
        })
        .collect();
    posts.sort_unstable_by_key(|post| (Reverse(post.date), post.page.slug));
    posts
});

fn visible_posts() -> impl Iterator<Item = &'static Post> {
    POSTS.iter().filter(|post| !post.page.frontmatter.hidden)
}

pub(super) fn routes() -> Router {
    // Nesting "/" at "/blog" preserves the established /blog/index.md URL.
    let mut router = Router::new().page("/", Archive);
    for post in POSTS.iter() {
        let page = CompiledPage::new(post.page, INTRO, Article { post });
        router = router.page(page.path_in(routes::BLOG), page);
    }
    router
}

#[derive(Clone, Copy)]
struct Archive;

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for Archive {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render_head(&self, cx: &mut WebContext<L, B>) -> impl proa_core::SyncHeadOperation {
        INDEX.apply(cx)
    }

    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let count = visible_posts().count();
        html_sync! {
            <section class="blog-archive" data-component="blog-archive">
                <header class="blog-archive-header">
                    <h1>{LABEL}</h1>
                    <p>{INTRO}</p>
                </header>
                {if let Some(post) = visible_posts().next() {
                    html_sync! {
                        <a class="blog-feature" href={post.page.route_path} aria-label={post.page.title}>
                            {CoverArt { terminal: post.terminal_cover, class: Some("blog-feature-art") }}
                            <div class="blog-feature-copy">
                                <div class="blog-post-meta">
                                    {if let Some(label) = post.category {
                                html_sync! { <span class="blog-category">{label}</span> }
                            }}
                                    <time datetime={post.date}>{post.display_date.as_str()}</time>
                                </div>
                                <h2>{post.page.title}</h2>
                                <p>{post.page.description}</p>
                                <span class="blog-feature-link">"Read the post "<span aria-hidden="true">"→"</span></span>
                            </div>
                        </a>
                    }
                }}
                <div class="blog-list">
                    <header>
                        <h2>{ALL_POSTS}</h2>
                        <span>{count}{if count == 1 { " post" } else { " posts" }}</span>
                    </header>
                    <ul class="blog-posts">
                        {for post in visible_posts() {
                            html_sync! {
                                <li>
                                    <a href={post.page.route_path} class="blog-post-link">
                                        <time datetime={post.date}>{post.display_date.as_str()}</time>
                                        <div>
                                            <h3>{post.page.title}</h3>
                                            <p>{post.page.description}</p>
                                        </div>
                                        <span aria-hidden="true">"→"</span>
                                    </a>
                                </li>
                            }
                        }}
                    </ul>
                </div>
            </section>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for Archive {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        md_sync! { r###"
            # {TITLE}

            {INTRO}

            {for post in visible_posts() {
                md_sync! { "- [{post.page.title}]({Url(post.page.route_path)}) · {post.date}. {post.page.description}\n" }
            }}
            "###
        }
        .render_md(cx)
    }
}

#[derive(Clone, Copy)]
struct Article {
    post: &'static Post,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for Article {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let page = self.post.page;
        html_sync! {
            <article class="blog-article" data-component="blog-article">
                <a class="blog-back" href={routes::BLOG}><span aria-hidden="true">"←"</span>{ALL_POSTS}</a>
                <header class="blog-article-header">
                    <div class="blog-cover" data-short-title={self.post.cover_title.is_some().then_some("true")}>
                        <div class="blog-cover-copy">
                            {if let Some(label) = self.post.category {
                                html_sync! { <span class="blog-category">{label}</span> }
                            }}
                            <h1 aria-label={page.title}>{self.post.cover_title.unwrap_or(page.title)}</h1>
                            <p>{page.description}</p>
                        </div>
                        {CoverArt { terminal: self.post.terminal_cover, class: Some("blog-cover-art") }}
                    </div>
                    <div class="blog-byline">
                        <p class="blog-post-meta">
                            <span class="blog-author-mark" aria-hidden="true">{ProaLogoMark::default()}</span>
                            <span>{self.post.author}</span>
                            <span aria-hidden="true">"·"</span>
                            <time datetime={self.post.date}>{self.post.display_date.as_str()}</time>
                        </p>
                        {DocsArticleActions { page }}
                    </div>
                </header>
                <div class="blog-reading-layout">
                    {ArticleOutline::new(page.toc)}
                    <div class="docs-article prose blog-prose">
                        // The MDX compiler renders and escapes the authored source at build time.
                        {StaticRaw(page.article_html)}
                        <a class="blog-quickstart" href={routes::DOCS}>"Read the quickstart"<span aria-hidden="true">"→"</span></a>
                    </div>
                </div>
            </article>
        }
        .render(cx)
    }
}

// Decorative cover shared by the archive and article. Posts opt in to the
// illustrated terminal through frontmatter. Other stories use the brand mark.
struct CoverArt {
    terminal: bool,
    class: Option<&'static str>,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for CoverArt {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let variant = if self.terminal { "terminal" } else { "mark" };
        html_sync! {
            <div data-cover-art data-variant={variant} class={self.class} aria-hidden="true">
                {if self.terminal {
                    html_sync! {
                        <div class="blog-terminal">
                            <div class="blog-terminal-bar">
                                <i></i>
                                <i></i>
                                <i></i>
                            </div>
                            <div class="blog-terminal-lines">
                                <div>
                                    <span>"$ "</span>
                                    "proa new site hello-proa"
                                </div>
                                <div>
                                    <span>"$ "</span>
                                    "cd hello-proa"
                                </div>
                                <div>
                                    <span>"$ "</span>
                                    "proa run dev --open"
                                </div>
                                <div>
                                    <b>"✓ ready"</b>
                                    <span>" · live reload on"</span>
                                </div>
                            </div>
                        </div>
                    }
                } else {
                    ProaLogoMark { class: "blog-cover-mark" }
                }}
            </div>
        }
        .render(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_cover_variants_expose_a_customizable_decorative_root() {
        for (terminal, variant) in [(true, "terminal"), (false, "mark")] {
            let html = proa_core::render_to_string(CoverArt {
                terminal,
                class: Some("custom-cover"),
            });
            let root = html.split_once('>').unwrap().0;
            assert!(root.contains("data-cover-art"));
            assert!(root.contains(&format!(r#"data-variant="{variant}""#)));
            assert!(root.contains(r#"class="custom-cover""#));
            assert!(root.contains(r#"aria-hidden="true""#));
            assert_eq!(html.contains(r#"class="blog-terminal""#), terminal);
            assert_eq!(html.contains(r#"class="blog-cover-mark""#), !terminal);
        }
    }
}
