// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Read an HTTP Archive locally. Keep only the fields needed for attribution.
//! Never follow a captured URL or forward headers, cookies, bodies or page titles.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use anyhow::{bail, Context, Result};
use reqwest::Url;
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
struct Archive {
    log: Log,
}

#[derive(Deserialize)]
struct Log {
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    pageref: Option<String>,
    #[serde(rename = "_resourceType")]
    resource_type: Option<String>,
    request: Request,
    response: Response,
}

#[derive(Deserialize)]
struct Request {
    method: String,
    url: String,
    #[serde(default, rename = "headers", deserialize_with = "destination")]
    destination: Option<String>,
}

// Discard headers as soon as this request is read. HAR has no standard
// resource type, so use the fetch destination when the exporter omits it.
fn destination<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    struct Header {
        name: String,
        value: String,
    }
    Ok(Vec::<Header>::deserialize(de)?
        .into_iter()
        .find(|h| h.name.eq_ignore_ascii_case("sec-fetch-dest"))
        .map(|h| h.value))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Response {
    // Some exporters use -1 for a request that never received a response.
    status: Option<i64>,
    body_size: Option<i64>,
    #[serde(rename = "_transferSize")]
    transfer_size: Option<i64>,
    content: Option<Content>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Content {
    mime_type: Option<String>,
    size: Option<i64>,
}

#[derive(Debug, Serialize)]
pub(super) struct Page {
    pub(super) route: Option<String>,
    transfer_bytes: Option<u64>,
    body_bytes: Option<u64>,
    decoded_bytes: Option<u64>,
    modules: Vec<Module>,
}

#[derive(Debug, Serialize)]
struct Module {
    kind: &'static str,
    file: String,
    status: u16,
    transfer_bytes: Option<u64>,
    body_bytes: Option<u64>,
    decoded_bytes: Option<u64>,
}

#[derive(Default)]
struct Capture {
    documents: Vec<String>,
    modules: Vec<Module>,
}

impl Entry {
    fn document(&self, path: &str) -> bool {
        if let Some(kind) = &self.resource_type {
            return kind.eq_ignore_ascii_case("document");
        }
        if let Some(destination) = &self.request.destination {
            return matches!(destination.as_str(), "document" | "iframe" | "frame");
        }
        // HTML error pages served for unavailable modules are not navigations.
        if classify(path).is_some() {
            return false;
        }
        self.response
            .content
            .as_ref()
            .and_then(|content| content.mime_type.as_deref())
            .is_some_and(|mime| {
                mime.split(';')
                    .next()
                    .is_some_and(|ty| ty.trim().eq_ignore_ascii_case("text/html"))
            })
    }
}

fn classify(path: &str) -> Option<(&'static str, &str)> {
    let (dir, file) = path.rsplit_once('/')?;
    let name = file.strip_suffix(".js")?;
    let kind = match name {
        _ if dir.ends_with("/rsjs/island") && !name.is_empty() => "module",
        "rsjs-runtime" => "core",
        "rsjs-runtime-query" => "query",
        _ if dir.ends_with("/rsjs") => {
            let (kind, hash) = name.rsplit_once('.')?;
            if hash.len() != proa_assets::FINGERPRINT_LENGTH
                || !hash.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return None;
            }
            match kind {
                "runtime" => "core",
                "query" => "query",
                _ => return None,
            }
        }
        _ => return None,
    };
    Some((kind, file))
}

// A missing or negative HAR size means unknown. Preserve recorded zeroes,
// including cache hits. Never replace transfer body sizes with decoded sizes.
fn size(value: Option<i64>) -> Option<u64> {
    value?.try_into().ok()
}

fn total(mut sizes: impl Iterator<Item = Option<u64>>) -> Option<u64> {
    sizes.try_fold(0u64, |sum, size| sum.checked_add(size?))
}

fn pages(archive: Archive) -> Vec<Page> {
    // Keep captures separate even on repeated visits to the same route. Some
    // exporters omit pageref. Attribute that group only with one document.
    let mut groups = BTreeMap::new();
    let mut captures: Vec<Capture> = Vec::new();
    for entry in archive.log.entries {
        let Ok(url) = Url::parse(&entry.request.url) else {
            continue;
        };
        if !matches!(url.scheme(), "http" | "https") {
            continue;
        }
        let document = entry.document(url.path());
        let Entry {
            pageref,
            request,
            response,
            ..
        } = entry;
        let Some(status) = response.status.and_then(|s| u16::try_from(s).ok()) else {
            continue;
        };
        // Error documents can display a page and load modules too. Count them
        // before resolving ambiguity, but never count failed script requests.
        let successful = (200..300).contains(&status) || status == 304;
        if !(successful || document && (400..600).contains(&status)) {
            continue;
        }
        let index = *groups.entry(pageref).or_insert_with(|| {
            captures.push(Capture::default());
            captures.len() - 1
        });
        let capture = &mut captures[index];
        if document {
            capture.documents.push(url.path().to_owned());
            continue;
        }
        if request.method != "GET" {
            continue;
        }
        let Some((kind, file)) = classify(url.path()) else {
            continue;
        };
        capture.modules.push(Module {
            kind,
            file: file.to_owned(),
            status,
            // Optional exporter extension. A cache hit can have zero transfer
            // even if the archive includes a nonzero response body size.
            transfer_bytes: size(response.transfer_size),
            body_bytes: if status == 304 {
                Some(0)
            } else {
                size(response.body_size)
            },
            decoded_bytes: size(response.content.and_then(|content| content.size)),
        });
    }
    captures
        .into_iter()
        .filter_map(|mut capture| {
            let route = (capture.documents.len() == 1).then(|| capture.documents.remove(0));
            if route.is_none() && capture.modules.is_empty() {
                return None;
            }
            Some(Page {
                route,
                transfer_bytes: total(capture.modules.iter().map(|m| m.transfer_bytes)),
                body_bytes: total(capture.modules.iter().map(|m| m.body_bytes)),
                decoded_bytes: total(capture.modules.iter().map(|m| m.decoded_bytes)),
                modules: capture.modules,
            })
        })
        .collect()
}

pub(super) fn measure(path: &Path) -> Result<Vec<Page>> {
    let input = File::open(path).with_context(|| format!("open HAR {}", path.display()))?;
    // A serde type mismatch can quote the bad value. Even errors should
    // not print a raw request URL or other untrusted archive contents.
    let mut input = BufReader::new(input);
    if input.fill_buf()?.starts_with(b"\xef\xbb\xbf") {
        input.consume(3);
    }
    let archive = serde_json::from_reader(input).map_err(|err| {
        anyhow::anyhow!(
            "invalid HAR at line {}, column {}",
            err.line(),
            err.column()
        )
    })?;
    Ok(pages(archive))
}

fn bytes(n: Option<u64>) -> String {
    n.map_or_else(|| "unknown".to_owned(), |bytes| bytes.to_string())
}

pub(super) fn print(pages: &[Page], json: bool) -> Result<()> {
    if pages.is_empty() {
        bail!("no document or successful RSJS request in this HAR");
    }
    if json {
        println!("{}", serde_json::to_string_pretty(pages)?);
        return Ok(());
    }
    for page in pages {
        println!(
            "{}",
            page.route.as_deref().unwrap_or("(unattributed requests)")
        );
        if page.modules.is_empty() {
            println!("  No matching RSJS requests captured");
            continue;
        }
        println!(
            "  {:>12} {:>10} {:>10}  {:>6}  Kind    File",
            "Transfer (B)", "Body (B)", "Decoded", "Status"
        );
        for module in &page.modules {
            println!(
                "  {:>12} {:>10} {:>10}  {:>6}  {:<7} {}",
                bytes(module.transfer_bytes),
                bytes(module.body_bytes),
                bytes(module.decoded_bytes),
                module.status,
                module.kind,
                module.file
            );
        }
        let count = page.modules.len();
        let unit = if count == 1 { "request" } else { "requests" };
        println!(
            "  {:>12} {:>10} {:>10}          {count} {unit}",
            bytes(page.transfer_bytes),
            bytes(page.body_bytes),
            bytes(page.decoded_bytes),
        );
    }
    Ok(())
}
