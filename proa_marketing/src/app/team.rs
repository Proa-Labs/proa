// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use const_format::concatcp;
use proa_core::{
    ClassList, ComponentRole, DataLoader, HeadMetadata, MdRenderSync, WebContext, WebRenderSync,
    WriteBuf, WriteError,
};
use proa_macros::{html_sync, md_sync, omit};

use crate::{
    components::icons::ExternalLinkIcon,
    data::{routes, site},
    utils::document::Url,
};

const TITLE: &str = "Meet the team";
const INTRO: &str = "The people behind Proa.";

const HARIRI_WEBSITE: &str = "hariri.dev";
const HARIRI_GITHUB: &str = "hariria";

const MEMBERS: &[TeamMember] = &[TeamMember {
    name: "Andrew Hariri",
    role: "Founder",
    organization: site::ORGANIZATION,
    portrait: "public/images/team/andrew-hariri.jpg",
    class: None,
    links: &[
        TeamLink {
            class: None,
            label: "Website",
            destination: HARIRI_WEBSITE,
            href: concatcp!("https://", HARIRI_WEBSITE, "/"),
        },
        TeamLink {
            class: None,
            label: "GitHub",
            destination: concatcp!("@", HARIRI_GITHUB),
            href: concatcp!(site::GITHUB_ORIGIN, "/", HARIRI_GITHUB),
        },
        TeamLink {
            class: None,
            label: "X",
            destination: site::SOCIAL_HANDLE,
            href: site::SOCIAL_URL,
        },
    ],
}];

pub(super) const TEAM: TeamPage = TeamPage::new(MEMBERS);

#[derive(Clone, Copy)]
pub(super) struct TeamPage {
    members: &'static [TeamMember],
    class: Option<&'static str>,
}

impl TeamPage {
    const fn new(members: &'static [TeamMember]) -> Self {
        Self {
            members,
            class: None,
        }
    }
}

#[derive(Clone, Copy)]
struct TeamMember {
    name: &'static str,
    role: &'static str,
    organization: &'static str,
    portrait: &'static str,
    class: Option<&'static str>,
    links: &'static [TeamLink],
}

#[derive(Clone, Copy)]
struct TeamLink {
    class: Option<&'static str>,
    label: &'static str,
    destination: &'static str,
    href: &'static str,
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for TeamPage {
    const ROLE: ComponentRole = ComponentRole::PAGE;

    fn render_head(&self, cx: &mut WebContext<L, B>) -> impl proa_core::SyncHeadOperation {
        cx.head_mut().metadata(HeadMetadata {
            title: concatcp!("Team: ", site::ORGANIZATION_NAME).into(),
            description: concatcp!(
                "Meet the people behind Proa and ",
                site::ORGANIZATION_NAME,
                "."
            )
            .into(),
            canonical: routes::TEAM.into(),
            ..Default::default()
        })
    }

    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let classes = ClassList::<2>::new().add("team-page").add_opt(self.class);
        html_sync! {
            <article data-team-page data-component="team-page" class={classes}>
                <header class="editorial-cover">
                    <div>
                        <p class="editorial-label">{site::ORGANIZATION_NAME}</p>
                        <h1>{TITLE}</h1>
                        <p class="editorial-intro">{INTRO}</p>
                    </div>
                </header>
                {for &member in self.members {
                    member
                }}
            </article>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for TeamMember {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let classes = ClassList::<2>::new().add("team-member").add_opt(self.class);
        html_sync! {
            <section data-team-member data-component="team-member" class={classes}>
                <img src={cx.url(self.portrait)} alt={self.name} width="460" height="460" />
                <div>
                    <h2>{self.name}</h2>
                    <p>{self.role}", "{self.organization}</p>
                </div>
                <ul>
                    {for &link in self.links {
                        link
                    }}
                </ul>
            </section>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for TeamPage {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        omit!(
            &site::ORGANIZATION_NAME,
            "The organization appears in each profile"
        );
        md_sync! { r###"
            # {TITLE}

            {INTRO}

            {for &member in self.members {
                member
            }}
            "###
        }
        .render_md(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for TeamMember {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        md_sync! { r###"
            ## {self.name}

            {self.role}, {self.organization}

            ![{self.name}]({cx.url(self.portrait)})

            {for &link in self.links {
                link
            }}
            "###
        }
        .render_md(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for TeamLink {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        const ICON_SIZE: u8 = 15;
        html_sync! {
            <li data-team-link class={self.class}>
                <a href={self.href} rel="me noreferrer noopener" target="_blank">
                    {self.label}
                    " "
                    <span>{self.destination}</span>
                    {ExternalLinkIcon::new(ICON_SIZE)}
                </a>
            </li>
        }
        .render(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> MdRenderSync<L, B> for TeamLink {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        omit!(
            self.destination,
            "The Markdown link already contains the full address"
        );
        omit!(ExternalLinkIcon, "Decorative external-link icon");
        md_sync! { "- [{self.label}]({Url(self.href)})\n" }.render_md(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_share_link_targets_and_only_show_short_handles_in_html() {
        let link = TeamLink {
            label: "Work & writing",
            destination: "@someone",
            href: "https://example.org/someone",
            class: Some("profile-link"),
        };
        let html = proa_core::render_to_string(link);
        let markdown = crate::utils::document::render_markdown(link);
        assert!(html.contains(r#"class="profile-link""#));
        assert!(html.contains(r#"href="https://example.org/someone""#));
        assert!(html.contains(r#"rel="me noreferrer noopener""#));
        assert!(html.contains("Work &amp; writing <span>@someone</span>"));
        assert_eq!(
            markdown.trim(),
            r"- [Work \& writing](https://example.org/someone)"
        );
    }
}
