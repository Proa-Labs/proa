// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use axum::http::{header::ACCEPT, HeaderMap, HeaderValue};

pub(crate) fn token_count_header_value(source: &str) -> HeaderValue {
    HeaderValue::from_str(&estimated_token_count(source).to_string())
        .expect("numeric token estimate should be a valid header value")
}

fn estimated_token_count(source: &str) -> usize {
    let non_whitespace = source.chars().filter(|ch| !ch.is_whitespace()).count();
    non_whitespace.saturating_add(3) / 4
}

pub(crate) fn accepts_markdown(headers: &HeaderMap) -> bool {
    headers.get_all(ACCEPT).iter().any(|value| {
        value
            .to_str()
            .is_ok_and(|accept| accept.split(',').any(accept_item_allows_markdown))
    })
}

fn accept_item_allows_markdown(item: &str) -> bool {
    let mut parts = item.split(';').map(str::trim);
    let Some(media_type) = parts.next() else {
        return false;
    };

    if !media_type.eq_ignore_ascii_case("text/markdown") {
        return false;
    }

    parts.all(|part| {
        let Some(q) = part.strip_prefix("q=") else {
            return true;
        };

        q.trim()
            .parse::<f32>()
            .map(|quality| quality > 0.0)
            .unwrap_or(true)
    })
}

#[cfg(test)]
mod tests {
    use super::{accepts_markdown, token_count_header_value};
    use axum::http::{header::ACCEPT, HeaderMap, HeaderValue};

    #[test]
    fn markdown_negotiation_honors_media_type_and_quality() {
        let mut headers = HeaderMap::new();
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("text/html, text/markdown; q=0.8"),
        );
        assert!(accepts_markdown(&headers));

        headers.insert(ACCEPT, HeaderValue::from_static("text/markdown; q=0"));
        assert!(!accepts_markdown(&headers));
    }

    #[test]
    fn token_estimate_rounds_up_and_excludes_whitespace() {
        assert_eq!(token_count_header_value("1234 5678"), "2");
        assert_eq!(token_count_header_value("123456789"), "3");
    }
}
