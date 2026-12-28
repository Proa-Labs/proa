// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Optional transfer encoding for a public layout visit. Nothing here
//! interprets HTML or decides which elements the browser may retain.

use std::ops::Range;

use bytes::Bytes;
use http::{HeaderMap, HeaderValue};
use sha2::{Digest, Sha256};

pub(crate) const MEDIA: &str = "application/vnd.proa.outlet.v1";
const HEADER: &str = "x-proa-outlet";
const VERSION: &str = "v1";
const START: &str = "<!--proa:outlet:";
const END: &str = "<!--/proa:outlet-->";
const MAX_LAYOUT: usize = 64 * 1024;
const MAX_PREFIX: usize = 128 * 1024;

/// Only an exact version offer or one lower-case SHA-256 identifier.
/// Unknown versions and ambiguous requests keep the normal JSON format.
pub(crate) fn offer(headers: &HeaderMap) -> Option<HeaderValue> {
    let mut values = headers.get_all(HEADER).iter();
    let value = values.next()?;
    let text = value.to_str().ok()?;
    if values.next().is_some() {
        return None;
    }
    if text != VERSION {
        let hash = text.strip_prefix("v1.")?;
        if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
    }
    Some(value.clone())
}

/// A single line of JSON followed by exactly `bytes` bytes of UTF-8 HTML.
/// The document prefix (including the head) and linked assets always travel
/// with the Page. Only the two byte-identical runs around it can be omitted.
#[derive(serde::Serialize)]
struct Frame<'a> {
    key: &'a str,
    prefix: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    layout: Option<[&'a str; 2]>,
    bytes: usize,
    assets: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<&'a str>,
}

pub(crate) struct Transfer {
    header: Vec<u8>,
    content: Range<usize>,
}

impl Transfer {
    pub(crate) fn prepare(
        document: &str,
        assets: &str,
        title: Option<&str>,
        revision: &str,
        offer: &HeaderValue,
    ) -> Option<Self> {
        // These are compression hints, not a parser or a trust boundary.
        // A lookalike inside a script can at worst reduce reuse. Regardless
        // of the chosen offsets we reconstruct every original byte before
        // HTML parsing, including table context, comments and noscript.
        let body = document.find("<body")?;
        let marker = document.rfind(START)?;
        let number = document.get(marker + START.len()..)?.split_once("-->")?.0;
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let start = marker + START.len() + number.len() + "-->".len();
        let end = start + document[start..].find(END)?;
        let prefix = &document[..body];
        let before = document.get(body..start)?;
        let after = &document[end..];
        if before.len() + after.len() > MAX_LAYOUT || prefix.len() + assets.len() > MAX_PREFIX {
            return None;
        }

        // Lengths disambiguate where one retained run ends and the next
        // begins. Never rely on the route's numeric registration alone.
        let mut hash = Sha256::new();
        for value in [VERSION, revision, before, after] {
            hash.update((value.len() as u64).to_be_bytes());
            hash.update(value.as_bytes());
        }
        let key = format!("{VERSION}.{:x}", base16ct::HexDisplay(&hash.finalize()));
        let mut header = serde_json::to_vec(&Frame {
            key: &key,
            prefix,
            layout: (offer.as_bytes() != key.as_bytes()).then_some([before, after]),
            bytes: end - start,
            assets,
            title,
        })
        .ok()?;
        if header.len() > MAX_PREFIX {
            return None;
        }
        header.push(b'\n');
        Some(Self {
            header,
            content: start..end,
        })
    }

    /// The render is finished. Give route middleware a normal, readable
    /// body with a known length. Deferring it as a render stream would hide
    /// the content and overwrite an intervening middleware's replacement.
    pub(crate) fn body(mut self, document: String) -> Bytes {
        // A matching layout usually frees enough room for the control line.
        // Keep the article at its original offset and send a shared slice.
        let mut document = document.into_bytes();
        if let Some(offset) = self.content.start.checked_sub(self.header.len()) {
            document[offset..self.content.start].copy_from_slice(&self.header);
            return Bytes::from(document).slice(offset..self.content.end);
        }
        // The first response also carries the layout. Append the raw article
        // once, without JSON-escaping or copying the rest of the document.
        self.header.extend_from_slice(&document[self.content]);
        self.header.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn transfer(doc: &str, revision: &str, key: &str) -> (Value, Vec<u8>) {
        let key = HeaderValue::from_str(key).unwrap();
        let frame = Transfer::prepare(doc, "a\nb", Some("Reading\nlist"), revision, &key).unwrap();
        let body = frame.body(doc.into());
        let split = body.iter().position(|&c| c == b'\n').unwrap();
        let header: Value = serde_json::from_slice(&body[..split]).unwrap();
        assert_eq!(header["assets"], "a\nb");
        assert_eq!(header["title"], "Reading\nlist");
        let content = body[split + 1..].to_vec();
        assert_eq!(header["bytes"], content.len());
        (header, content)
    }

    fn restore(header: &Value, layout: &Value, body: &[u8]) -> String {
        [
            header["prefix"].as_str().unwrap(),
            layout[0].as_str().unwrap(),
            std::str::from_utf8(body).unwrap(),
            layout[1].as_str().unwrap(),
        ]
        .concat()
    }

    #[test]
    fn only_changed_content_and_document_prefix_travel_again() {
        let doc = |title: &str, page: &str| {
            format!(
                "<!doctype html><head><title>{title}</title></head><body class='light'>\
             <!--proa:outlet:1--><table><tbody><!--proa:outlet:2-->{page}\
             <!--/proa:outlet--></tbody></table><!--/proa:outlet--><footer>©</footer></body>"
            )
        };
        let a = doc("Short", "");
        let (full, body) = transfer(&a, "r1", "v1");
        assert!(body.is_empty());
        assert_eq!(restore(&full, &full["layout"], &body), a);
        let key = full["key"].as_str().unwrap();
        let rows = "<tr><td>日本語 ✨</td></tr>\n".repeat(4096);
        let b = doc("Long", &rows);
        let (second, body) = transfer(&b, "r1", key);
        assert!(second.get("layout").is_none());
        assert_eq!(body, rows.as_bytes());
        assert_eq!(restore(&second, &full["layout"], &body), b);

        for (revision, changed) in [
            ("r2", b.clone()),
            ("r1", b.replace("light", "dark")),
            ("r1", b.replace("©", "€")),
            ("r1", b.replace("outlet:2", "outlet:5")),
        ] {
            let (full, body) = transfer(&changed, revision, key);
            assert_ne!(full["key"], key);
            assert_eq!(restore(&full, &full["layout"], &body), changed);
        }
    }

    #[test]
    fn a_reused_layout_can_send_the_article_without_copying_it() {
        let doc = format!(
            "<body>{}<!--proa:outlet:1-->αβ<!--/proa:outlet--></body>",
            "menu".repeat(1024)
        );
        let (first, _) = transfer(&doc, "r1", "v1");
        let key = HeaderValue::from_str(first["key"].as_str().unwrap()).unwrap();
        let transfer = Transfer::prepare(&doc, "", None, "r1", &key).unwrap();
        let ptr = doc[transfer.content.clone()].as_ptr();
        let bytes = transfer.body(doc);
        let content = &bytes[bytes.len() - "αβ".len()..];
        assert_eq!(content, "αβ".as_bytes());
        assert_eq!(content.as_ptr(), ptr);
    }

    #[test]
    fn marker_lookalikes_cannot_drop_or_reinterpret_data() {
        let doc = "<script>const fake = '<body>'</script><body><!--proa:outlet:1-->\
                   <p>one</p><p>two</p><!--/proa:outlet-->\
                   <template><!--proa:outlet:0-->\\n<!--/proa:outlet--></template>";
        let (full, body) = transfer(doc, "r1", "v1");
        assert_eq!(restore(&full, &full["layout"], &body), doc);
        let changed = doc.replace("two", "é");
        let (next, body) = transfer(&changed, "r1", full["key"].as_str().unwrap());
        assert_eq!(restore(&next, &next["layout"], &body), changed);
    }

    #[test]
    fn malformed_offers_and_unsupported_shapes_use_the_normal_representation() {
        let mut headers = HeaderMap::new();
        assert!(offer(&headers).is_none());
        for token in ["v1", "v0", "", "v1.bad", "v1,v1", "v1.0000"] {
            headers.insert(HEADER, HeaderValue::from_static(token));
            assert_eq!(offer(&headers).is_some(), token == VERSION);
        }
        let valid = HeaderValue::from_str(&format!("v1.{}", "af".repeat(32))).unwrap();
        headers.insert(HEADER, valid.clone());
        assert!(offer(&headers).is_some());
        headers.append(HEADER, valid.clone());
        assert!(offer(&headers).is_none());
        let large = format!(
            "<body>{}<!--proa:outlet:1--><!--/proa:outlet-->",
            "x".repeat(MAX_LAYOUT)
        );
        for doc in [
            "<body>",
            "<body><!--proa:outlet:2-->",
            "<body><!--proa:outlet:x--><!--/proa:outlet-->",
            &large,
        ] {
            assert!(Transfer::prepare(doc, "", None, "r1", &valid).is_none());
        }
    }
}
