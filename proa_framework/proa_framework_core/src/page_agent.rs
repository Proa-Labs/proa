// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Delivery hints for server-rendered Pages, shared by server adapters.

use http::{header::USER_AGENT, HeaderMap};

/// A hint for a document visit. Always run the usual access checks. A caller
/// can set [`User-Agent`](https://www.rfc-editor.org/rfc/rfc9110#section-10.1.5)
/// to any value. An absent or unknown value keeps browser behavior.
///
/// [OpenAI](https://developers.openai.com/api/docs/bots) and
/// [Anthropic](https://support.claude.com/en/articles/8896518-does-anthropic-crawl-data-from-the-web-and-how-can-site-owners-block-the-crawler)
/// distinguish a person asking to read a page from search and training crawlers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageAgent {
    /// Browser, unknown client or missing header.
    Other,
    /// A product fetching a page for a person. Prefer authored Markdown
    /// when the route offers it and the request allows it.
    Reader,
    /// A crawler, link preview or command-line client. Prefer HTML.
    Fetcher,
}

impl PageAgent {
    /// Match product names, including the `compatible; Googlebot/…` form.
    /// Ignore lookalike names and URLs in a browser's product comments.
    pub fn from_headers(headers: &HeaderMap) -> Self {
        let Some(ua) = headers.get(USER_AGENT).and_then(|v| v.to_str().ok()) else {
            return Self::Other;
        };
        for token in ua.split([' ', '\t', '(', ')', ';', ',']) {
            let name = token.split_once('/').map_or(token, |(name, _)| name);
            if READERS
                .iter()
                .any(|product| name.eq_ignore_ascii_case(product))
            {
                return Self::Reader;
            }
            if FETCHERS
                .iter()
                .any(|product| name.eq_ignore_ascii_case(product))
            {
                return Self::Fetcher;
            }
        }
        Self::Other
    }

    /// For HTML, send resolved sections in document order to clients that
    /// may read the response without executing the Suspense swap script.
    pub fn prefers_in_order(self) -> bool {
        matches!(self, Self::Reader | Self::Fetcher)
    }
}

const READERS: &[&str] = &[
    "ChatGPT-User",
    "Claude-User",
    "Google-Gemini-CLI",
    "Google-GeminiNotebook",
    // Gemini CLI's default fetcher, known from observed requests.
    "GoogleAgent-URLContext",
    "MistralAI-User",
    "Perplexity-User",
];

const FETCHERS: &[&str] = &[
    "curl",
    "Wget",
    "GPTBot",
    "OAI-SearchBot",
    "ClaudeBot",
    "Claude-SearchBot",
    "PerplexityBot",
    "Googlebot",
    "bingbot",
    "Applebot",
    "DuckDuckBot",
    "Slackbot-LinkExpanding",
    "Discordbot",
    "Twitterbot",
    "facebookexternalhit",
    "LinkedInBot",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognize_products_even_with_a_browser_prefix() {
        let mut headers = HeaderMap::new();
        assert_eq!(PageAgent::from_headers(&headers), PageAgent::Other);
        for (ua, agent) in [
            (
                "Mozilla/5.0 (compatible; ChatGPT-User/1.0)",
                PageAgent::Reader,
            ),
            ("Claude-User (claude-code/2.1)", PageAgent::Reader),
            (
                "Mozilla/5.0 Chrome/116.0 (compatible; Googlebot/2.1) Mobile",
                PageAgent::Fetcher,
            ),
            (
                "Slackbot-LinkExpanding 1.0 (+https://api.slack.com/robots)",
                PageAgent::Fetcher,
            ),
            ("CURL/8.7.1", PageAgent::Fetcher),
            ("NotGPTBot/1.4 curlish/1.0", PageAgent::Other),
            (
                "Mozilla/5.0 (+https://example.org/Claude-User)",
                PageAgent::Other,
            ),
            ("MyRobot/1.0", PageAgent::Other),
        ] {
            headers.insert(USER_AGENT, ua.parse().unwrap());
            assert_eq!(PageAgent::from_headers(&headers), agent, "{ua}");
        }
    }
}
