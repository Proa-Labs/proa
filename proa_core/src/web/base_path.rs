// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::{borrow::Cow, collections::BTreeMap, fmt, sync::Arc};

use crate::shared::attr_value::AttrValue;
use crate::{DataLoader, WebContext, WriteBuf, WriteError};

/// The browser-visible mount path of an application behind a prefix-stripping proxy.
///
/// Configure once at startup. This affects outgoing URLs, not incoming routing.
/// Empty and `/` select the origin root; a trailing slash is normalized away.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct BasePath(Option<Arc<str>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("base path must be empty or an absolute URL path without empty/dot segments, a query, or a fragment")]
pub struct InvalidBasePath;

impl BasePath {
    pub fn new(path: &str) -> Result<Self, InvalidBasePath> {
        if path.is_empty() || path == "/" {
            return Ok(Self::default());
        }
        let path = path.strip_suffix('/').unwrap_or(path);
        if !path.starts_with('/') || path.contains(['?', '#', '\\']) {
            return Err(InvalidBasePath);
        }
        let uri: http::Uri = path.parse().map_err(|_| InvalidBasePath)?;
        if uri.path() != path || uri.authority().is_some() || uri.scheme().is_some() {
            return Err(InvalidBasePath);
        }
        validate_segments(path)?;
        Ok(Self(Some(Arc::from(path))))
    }

    /// Normalized prefix, or the empty string for an application at `/`.
    pub fn as_str(&self) -> &str {
        self.0.as_deref().unwrap_or("")
    }

    /// Prefix an unprefixed application-local root-relative URL.
    ///
    /// Pass the application's unprefixed path (for example `/static/app.css`).
    /// External, protocol-relative, document-relative, query-only and fragment
    /// references pass through. This is URL composition, not URL sanitization.
    /// The returned attribute value shares the prefix and allocates no string.
    pub fn url<'a>(&self, path: &'a str) -> AppUrl<'a> {
        AppUrl(UrlKind::Path(self.clone(), Cow::Borrowed(path)))
    }

    /// [`url`](Self::url) for a path built at run time.
    pub fn url_owned(&self, path: String) -> AppUrl<'static> {
        AppUrl(UrlKind::Path(self.clone(), Cow::Owned(path)))
    }
}

fn hex(byte: u8) -> Option<u8> {
    (byte as char).to_digit(16).map(|value| value as u8)
}

// Reject dot segments and separators even when percent-encoded. Count dots
// while scanning so checking a link prefix never allocates a decoded copy.
fn validate_segments(path: &str) -> Result<(), InvalidBasePath> {
    let relative = path.strip_prefix('/').ok_or(InvalidBasePath)?;
    for segment in relative.split('/') {
        let mut all_dots = true;
        let mut len = 0usize;
        let mut bytes = segment.bytes();
        while let Some(byte) = bytes.next() {
            let byte = if byte == b'%' {
                let high = bytes.next().and_then(hex).ok_or(InvalidBasePath)?;
                let low = bytes.next().and_then(hex).ok_or(InvalidBasePath)?;
                high * 16 + low
            } else {
                byte
            };
            if byte.is_ascii_control() || matches!(byte, b'/' | b'\\') {
                return Err(InvalidBasePath);
            }
            all_dots &= byte == b'.';
            len += 1;
        }
        if all_dots && len <= 2 {
            return Err(InvalidBasePath);
        }
    }
    Ok(())
}

/// Browser URLs prepared by a framework adapter for one public asset catalog.
///
/// Keys are paths relative to the public directory. Values are complete,
/// ready-to-render URLs, including any deployment prefix.
#[derive(Clone, Debug)]
pub struct PublicAssetUrls(Arc<BTreeMap<String, Arc<str>>>);

impl PublicAssetUrls {
    pub fn new(urls: BTreeMap<String, Arc<str>>) -> Self {
        Self(Arc::new(urls))
    }

    pub fn get(&self, logical: &str) -> Option<&str> {
        self.0.get(logical).map(AsRef::as_ref)
    }

    pub(super) fn resolve<'a>(urls: Option<&Self>, logical: &'a str) -> AppUrl<'a> {
        if let Some(urls) = urls {
            // Literal filenames can contain URL delimiters. A catalog entry
            // for the exact spelling takes precedence and is already encoded.
            if let Some(url) = urls.0.get(logical) {
                return AppUrl(UrlKind::Public {
                    url: url.clone(),
                    suffix: "",
                });
            }
            if let Some(split) = logical.find(['?', '#']) {
                let (path, suffix) = logical.split_at(split);
                if let Some(url) = urls.0.get(path) {
                    return AppUrl(UrlKind::Public {
                        url: url.clone(),
                        suffix,
                    });
                }
            }
        }
        AppUrl(UrlKind::MissingPublic(logical))
    }
}

/// Files the framework itself puts in front of a browser, such as the RSJS
/// runtime and island modules, published under content-hashed names.
///
/// Keys are the logical names the framework knows a file by. Each value is
/// the file's path from the origin root, with no leading slash and no
/// deployment prefix: one build output is the same under every mount and on
/// any asset host, so the prefix is added when a URL is written.
#[derive(Clone, Debug, Default)]
pub struct FrameworkAssets(Arc<FrameworkAssetIndex>);

#[derive(Debug, Default)]
struct FrameworkAssetIndex {
    /// The files are stored with the public files, so they are also on a
    /// host that serves those in place of this server.
    hosted: bool,
    by_logical: BTreeMap<String, FrameworkAsset>,
    integrity_by_path: BTreeMap<Arc<str>, Arc<str>>,
}

/// One published framework file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameworkAsset {
    /// Path from the origin root, such as `_proa/immutable/rsjs/runtime.<hash>.js`.
    pub path: Arc<str>,
    /// Subresource Integrity value for the file's bytes.
    pub integrity: Arc<str>,
}

impl FrameworkAssets {
    pub fn new(assets: BTreeMap<String, FrameworkAsset>) -> Self {
        let integrity_by_path = assets
            .values()
            .map(|asset| (asset.path.clone(), asset.integrity.clone()))
            .collect();
        Self(Arc::new(FrameworkAssetIndex {
            hosted: false,
            by_logical: assets,
            integrity_by_path,
        }))
    }

    /// Declare the files part of the output a static host can serve. Their
    /// URLs then follow the request's asset prefix. Files that exist only in
    /// this process stay under the base path, where this server answers.
    pub fn hosted(self, hosted: bool) -> Self {
        let index = &*self.0;
        Self(Arc::new(FrameworkAssetIndex {
            hosted,
            by_logical: index.by_logical.clone(),
            integrity_by_path: index.integrity_by_path.clone(),
        }))
    }

    pub fn is_hosted(&self) -> bool {
        self.0.hosted
    }

    pub fn get(&self, logical: &str) -> Option<&FrameworkAsset> {
        self.0.by_logical.get(logical)
    }

    /// The integrity value of the file published at `path`.
    pub fn integrity(&self, path: &str) -> Option<&str> {
        self.0.integrity_by_path.get(path).map(AsRef::as_ref)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &FrameworkAsset)> {
        self.0
            .by_logical
            .iter()
            .map(|(logical, asset)| (logical.as_str(), asset))
    }
}

/// A URL composed without allocating an intermediate string.
///
/// Use directly in `href={...}`, `src={...}` or `action={...}`.
/// Use [`try_to_string`](Self::try_to_string) at the HTTP boundary if the
/// path may reference a managed public asset. Display shows a diagnostic
/// for an unresolved asset.
#[derive(Clone, Debug)]
pub struct AppUrl<'a>(UrlKind<'a>);

#[derive(Clone, Debug)]
enum UrlKind<'a> {
    Path(BasePath, Cow<'a, str>),
    Public { url: Arc<str>, suffix: &'a str },
    MissingPublic(&'a str),
}

impl AppUrl<'_> {
    /// Append one percent-encoded record ID or slug to an application path.
    /// The value can be any `Display` type. Pass it unescaped.
    ///
    /// ```
    /// # use proa_core::{BasePath, WriteError};
    /// let base = BasePath::new("/tracker").unwrap();
    /// let link = base.url("/issues").segment(42)?;
    /// assert_eq!(link.as_str(), "/tracker/issues/42");
    /// # Ok::<(), WriteError>(())
    /// ```
    ///
    /// Supply a root-relative path without a query or fragment. The prefix
    /// is copied as written, so use `/my%20docs` for a prefix with a space.
    /// Only the appended value is encoded.
    /// Empty segments and the special names `.` and `..` are rejected.
    pub fn segment(self, value: impl fmt::Display) -> Result<SegmentUrl, WriteError> {
        let UrlKind::Path(base, path) = self.0 else {
            return Err(WriteError::render(
                "cannot append a segment to a public asset",
            ));
        };
        let prefix = path.strip_suffix('/').unwrap_or(&path);
        if path != "/" && (prefix.contains(['?', '#']) || validate_segments(prefix).is_err()) {
            return Err(WriteError::render("expected a root-relative application path without a query, fragment or dot segments"));
        }
        let mut url = SegmentUrl {
            bytes: crate::SmallBuf::new(),
            mount_len: base.as_str().len(),
        };
        url.bytes.extend_str(base.as_str())?;
        url.bytes.extend_str(prefix)?;
        url.segment(value)
    }

    fn segments(&self) -> Result<(&str, &str), &str> {
        match &self.0 {
            UrlKind::Path(base_path, path) => {
                let path = path.as_ref();
                let prefix = if path.starts_with('/') && !path.starts_with("//") {
                    base_path.as_str()
                } else {
                    ""
                };
                Ok((prefix, path))
            }
            UrlKind::Public { url, suffix } => Ok((url, suffix)),
            UrlKind::MissingPublic(path) => Err(path),
        }
    }

    fn render_segments(&self) -> Result<(&str, &str), WriteError> {
        self.segments().map_err(missing_public)
    }

    /// Compose an owned URL, returning a render error for a missing asset.
    pub fn try_to_string(&self) -> Result<String, WriteError> {
        let (prefix, path) = self.render_segments()?;
        Ok([prefix, path].concat())
    }
}

/// An application URL with one or more encoded path segments. The first
/// 128 bytes fit inline. Longer URLs spill to a growable buffer.
pub struct SegmentUrl {
    bytes: SegmentBuffer,
    mount_len: usize,
}

impl SegmentUrl {
    /// Append another record ID or slug, treating any slashes as data.
    pub fn segment(mut self, value: impl fmt::Display) -> Result<Self, WriteError> {
        use fmt::Write;
        self.bytes.extend_str("/")?;
        let start = self.bytes.len();
        write!(SegmentWriter(&mut self.bytes), "{value}")
            .map_err(|_| WriteError::render("could not format the URL segment"))?;
        if matches!(&self.bytes.as_slice()[start..], b"" | b"." | b"..") {
            return Err(WriteError::render(
                "expected a nonempty URL segment other than . or ..",
            ));
        }
        Ok(self)
    }

    /// The mounted path with its appended segments percent-encoded.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(self.bytes.as_slice()).expect("URL built from UTF-8 and ASCII escapes")
    }
}

type SegmentBuffer = crate::SmallBuf<128>;

/// Percent-encode one path segment, including any `/` inside it.
///
/// Adapters use the same encoding for captured route parameters and
/// alternate links as [`AppUrl::segment`] uses for record IDs. This only
/// encodes bytes. Use `segment` to also check for empty and dot segments.
pub fn encode_path_segment(value: &str) -> impl Iterator<Item = &str> + fmt::Display {
    use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
    const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(value, SEGMENT)
}

struct SegmentWriter<'a>(&'a mut SegmentBuffer);

impl fmt::Write for SegmentWriter<'_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        for part in encode_path_segment(value) {
            self.0.extend_str(part).map_err(|_| fmt::Error)?;
        }
        Ok(())
    }
}

impl fmt::Debug for SegmentUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SegmentUrl").field(&self.as_str()).finish()
    }
}

impl fmt::Display for SegmentUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl AttrValue for SegmentUrl {
    fn should_render(&self) -> bool {
        true
    }

    fn url_str(&self) -> Option<&str> {
        Some(self.as_str())
    }

    fn render_attr_value<B: WriteBuf, L: DataLoader>(
        &self,
        cx: &mut WebContext<L, B>,
    ) -> Result<(), WriteError> {
        self.as_str().render_attr_value(cx)
    }
}

impl<L: DataLoader, B: WriteBuf> crate::MdRenderSync<L, B> for SegmentUrl {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        crate::MdRenderSync::render_md(self.as_str(), cx)
    }
}

impl<L: DataLoader, B: WriteBuf> crate::MdRender<L, B> for SegmentUrl {
    fn render_md(
        self,
        cx: &mut WebContext<L, B>,
    ) -> crate::RenderOutcome<impl std::future::Future<Output = Result<(), WriteError>>> {
        crate::RenderOutcome::<std::future::Ready<Result<(), WriteError>>>::Done(
            crate::MdRenderSync::render_md(self, cx),
        )
    }
}

impl<'a> TryIntoHeadUrl for &'a SegmentUrl {
    type Url = &'a str;
    fn try_into_head_url(self) -> Result<Self::Url, WriteError> {
        Ok(&self.as_str()[self.mount_len..])
    }
}

impl TryIntoHeadUrl for SegmentUrl {
    type Url = String;
    fn try_into_head_url(self) -> Result<Self::Url, WriteError> {
        Ok((&self).try_into_head_url()?.to_owned())
    }
}

/// A URL that head metadata accepts: a string, or the value `cx.url(...)`
/// returns.
///
/// Passing the `cx.url(...)` value itself, rather than a string made from it,
/// is what keeps a managed `public/...` asset and a deployment mount correct:
/// the head resolves application paths against its own trusted origin and
/// mount, so it needs the path before the request's prefix is applied.
///
/// ```
/// # use proa_core::{HeadMedia, WebContext};
/// let cx = WebContext::new();
/// let image = HeadMedia::from_url(cx.url("/og/home.png"))?;
/// let owned = HeadMedia::from_url(String::from("https://cdn.example/og.png"))?;
/// # let _ = (image, owned);
/// # Ok::<(), proa_core::WriteError>(())
/// ```
pub trait TryIntoHeadUrl {
    /// Borrowed when the input can lend its text, owned otherwise, so a
    /// caller that only reads the URL does not pay for a copy.
    type Url: AsRef<str> + Into<String>;

    /// Fails for a `public/...` path that the asset catalog does not contain.
    fn try_into_head_url(self) -> Result<Self::Url, WriteError>;
}

impl<'a> TryIntoHeadUrl for &'a str {
    type Url = &'a str;
    fn try_into_head_url(self) -> Result<Self::Url, WriteError> {
        Ok(self)
    }
}

impl TryIntoHeadUrl for String {
    type Url = String;
    fn try_into_head_url(self) -> Result<Self::Url, WriteError> {
        Ok(self)
    }
}

impl<'a> TryIntoHeadUrl for std::borrow::Cow<'a, str> {
    type Url = std::borrow::Cow<'a, str>;
    fn try_into_head_url(self) -> Result<Self::Url, WriteError> {
        Ok(self)
    }
}

// The owned string types an application is likely to keep a URL in. A plain
// `&str` parameter accepted all of these through deref coercion; a generic
// one has to name them.
macro_rules! impl_head_url_for_borrowed_strings {
    ($($ty:ty),* $(,)?) => {$(
        impl<'a> TryIntoHeadUrl for &'a $ty {
            type Url = &'a str;
            fn try_into_head_url(self) -> Result<Self::Url, WriteError> {
                Ok(self)
            }
        }
    )*};
}
impl_head_url_for_borrowed_strings!(String, Box<str>, Arc<str>, std::borrow::Cow<'_, str>);

impl<'a> TryIntoHeadUrl for AppUrl<'a> {
    type Url = std::borrow::Cow<'a, str>;
    fn try_into_head_url(self) -> Result<Self::Url, WriteError> {
        match self.0 {
            // The head applies its own mount to application paths, so it
            // receives the path without this request's prefix.
            UrlKind::Path(_, path) => Ok(path),
            // proa-perf-ok: one URL per head field, prepared once per page
            UrlKind::Public { url, suffix } => Ok([url.as_ref(), suffix].concat().into()),
            UrlKind::MissingPublic(path) => Err(missing_public(path)),
        }
    }
}

impl<'a> TryIntoHeadUrl for &'a AppUrl<'_> {
    type Url = std::borrow::Cow<'a, str>;
    fn try_into_head_url(self) -> Result<Self::Url, WriteError> {
        match &self.0 {
            UrlKind::Path(_, path) => Ok(std::borrow::Cow::Borrowed(path)),
            UrlKind::Public { url, suffix: "" } => Ok(std::borrow::Cow::Borrowed(url)),
            // proa-perf-ok: one URL per head field, prepared once per page
            UrlKind::Public { url, suffix } => Ok([url.as_ref(), suffix].concat().into()),
            UrlKind::MissingPublic(path) => Err(missing_public(path)),
        }
    }
}

fn missing_public(path: &str) -> WriteError {
    WriteError::render(format!("public asset `public/{path}` is missing"))
}

impl fmt::Display for AppUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.segments() {
            Ok((prefix, path)) => {
                f.write_str(prefix)?;
                f.write_str(path)
            }
            Err(path) => write!(f, "missing public asset `public/{path}`"),
        }
    }
}

impl AttrValue for AppUrl<'_> {
    fn should_render(&self) -> bool {
        true
    }

    fn url_str(&self) -> Option<&str> {
        match &self.0 {
            UrlKind::Path(_, path) => Some(path.as_ref()),
            UrlKind::Public { url, .. } => Some(url),
            UrlKind::MissingPublic(_) => None,
        }
    }

    fn render_attr_value<B: WriteBuf, L: DataLoader>(
        &self,
        cx: &mut WebContext<L, B>,
    ) -> Result<(), WriteError> {
        let (prefix, path) = self.render_segments()?;
        prefix.render_attr_value(cx)?;
        path.render_attr_value(cx)
    }
}

// Markdown composition uses the active URL/text escaping mode of the context.
impl<L: DataLoader, B: WriteBuf> crate::MdRenderSync<L, B> for AppUrl<'_> {
    fn render_md(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let (prefix, path) = self.render_segments()?;
        crate::MdRenderSync::render_md(prefix, cx)?;
        crate::MdRenderSync::render_md(path, cx)
    }
}

impl<L: DataLoader, B: WriteBuf> crate::MdRender<L, B> for AppUrl<'_> {
    fn render_md(
        self,
        cx: &mut WebContext<L, B>,
    ) -> crate::RenderOutcome<impl std::future::Future<Output = Result<(), WriteError>>> {
        crate::RenderOutcome::<std::future::Ready<Result<(), WriteError>>>::Done(
            crate::MdRenderSync::render_md(self, cx),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_mounts_and_composes_local_urls() {
        for input in ["", "/", "/apps/demo", "/apps/demo/"] {
            let base = BasePath::new(input).unwrap();
            let expected = input.trim_end_matches('/');
            for path in ["/", "/docs/start", "/static/app.css?v=2#main"] {
                assert_eq!(base.url(path).to_string(), format!("{expected}{path}"));
            }
            for path in [
                "https://cdn.test/a.js",
                "//cdn.test/a.js",
                "./a",
                "#a",
                "?q=1",
                "",
            ] {
                assert_eq!(base.url(path).to_string(), path);
            }
        }
        for path in [
            "/user/a%40example.test/proxy/3000/",
            "/user/a%20b/proxy/3000/",
            "/apps/%E2%9C%93/",
        ] {
            assert!(BasePath::new(path).is_ok(), "rejected {path:?}");
        }
    }

    #[test]
    fn rejects_paths_browsers_would_reinterpret() {
        for path in [
            "apps/demo",
            "//host",
            "/app//",
            "/a//b",
            "/a/./b",
            "/a/..",
            "/a/%2e%2e",
            "/a/%2f",
            "/a/%5c",
            "/a/%0a",
            "/a/%",
            "/a/%zz",
            "/a?x=1",
            "/a#b",
            "/a b",
            "/a\\b",
        ] {
            assert!(BasePath::new(path).is_err(), "accepted {path:?}");
        }
    }

    #[test]
    fn record_links_encode_each_segment_and_keep_the_mount_out_of_head_fields() {
        let base = BasePath::new("/tracker").unwrap();
        let link = base
            .url("/issues/")
            .segment(42)
            .unwrap()
            .segment("a/b ?#%\\雪-_.~")
            .unwrap();
        let path = "/issues/42/a%2Fb%20%3F%23%25%5C%E9%9B%AA-_.~";
        assert_eq!(link.as_str(), format!("/tracker{path}"));
        assert_eq!((&link).try_into_head_url().unwrap(), path);
        assert_eq!(link.try_into_head_url().unwrap(), path);
        assert_eq!(
            base.url("/").segment("/other").unwrap().as_str(),
            "/tracker/%2Fother"
        );
        assert_eq!(
            base.url("/").segment("%2e%2e").unwrap().as_str(),
            "/tracker/%252e%252e"
        );
        assert_eq!(
            base.url("/my%20docs").segment("a b").unwrap().as_str(),
            "/tracker/my%20docs/a%20b"
        );
        let slug = "x".repeat(300);
        let long = base.url("/issues").segment(&slug).unwrap();
        assert_eq!(long.as_str(), format!("/tracker/issues/{slug}"));
    }

    #[test]
    fn record_links_reject_invalid_prefixes_and_special_path_segments() {
        let base = BasePath::default();
        for prefix in [
            "",
            "a",
            "https://host",
            "//host",
            "/\\host",
            "/x?y",
            "/x#y",
            "/a//",
            "/a/..",
            "/%2E.",
            "/x%2fy",
            "/\t",
        ] {
            assert!(base.url(prefix).segment("ok").is_err(), "{prefix:?}");
        }
        for segment in ["", ".", ".."] {
            assert!(base.url("/issues").segment(segment).is_err());
        }
        assert!(WebContext::new().url("public/logo.svg").segment(1).is_err());
    }

    #[test]
    fn markdown_composition_matches_a_complete_url() {
        let base = BasePath::new("/apps/a-b").unwrap();
        let path = "/some_path?q=(value)&mode=dark";
        let mut composed = WebContext::new();
        crate::MdRenderSync::render_md(base.url(path), &mut composed).unwrap();
        let mut complete = WebContext::new();
        crate::MdRenderSync::render_md("/apps/a-b/some_path?q=(value)&mode=dark", &mut complete)
            .unwrap();
        assert_eq!(
            composed.into_output().as_slice(),
            complete.into_output().as_slice()
        );
    }

    #[test]
    fn attribute_composition_escapes_both_segments() {
        let url = BasePath::new("/apps/a&b").unwrap().url("/find?q=\"<&");
        let mut cx = WebContext::new();
        url.render_attr_value(&mut cx).unwrap();
        assert_eq!(
            cx.into_output().into_string(),
            "/apps/a&amp;b/find?q=&quot;&lt;&amp;"
        );
    }

    #[test]
    fn missing_public_assets_report_the_logical_path() {
        let mut cx = WebContext::new();
        let url = cx.url("public/img/missing.png");
        let error = url.try_to_string().unwrap_err();
        assert!(error.to_string().contains("public/img/missing.png"));
        assert_eq!(url.render_attr_value(&mut cx), Err(error.clone()));
        assert_eq!(crate::MdRenderSync::render_md(url, &mut cx), Err(error));
        assert!(cx.into_output().is_empty());
    }
}
