// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Typed fields, atomic validation, trusted URLs and context-correct serialization.
use crate::mode::ContentMode;
use crate::shared::escape::{escape_attr_value, escape_text};
use crate::{CspNonce, WriteBuf, WriteError};
use std::{any::Any, borrow::Cow, sync::Arc};
use url::Url;
const VALUE_LIMIT: usize = 16 * 1024;
const SLOT_LIMIT: usize = 128;
pub const HEAD_LIMIT: usize = 64 * 1024;

pub use crate::head_metadata::HeadMetadata;
use crate::{HeadTitle, HeadValue};
mod extended;
use extended::{ExtendedHead, PreparedExtended};

fn invalid() -> WriteError {
    WriteError::render("invalid managed head value")
}
pub(crate) fn missing_url_policy() -> WriteError {
    WriteError::render(
        "missing trusted URL policy. Configure `HeadConfig::default().with_urls(HeadUrlPolicy::new(origin, mount)?)` before `.with_defaults(...)` and install the config with `.with_head(...)`.",
    )
}
pub fn text(value: &str) -> Result<(), WriteError> {
    if value.len() > VALUE_LIMIT {
        Err(invalid())
    } else {
        Ok(())
    }
}
/// Trusted application configuration, never inferred from request headers.
#[derive(Clone, Debug)]
pub struct HeadUrlPolicy {
    base: Url,
    allowed_resources: Vec<url::Origin>,
    /// Path on this origin where a static host serves the published files,
    /// with a trailing slash. It is not under the mount.
    asset_path: Option<String>,
}
impl HeadUrlPolicy {
    /// Resolve head URLs against a trusted public origin and application mount.
    /// Both `"/"` and the empty mount from [`crate::BasePath::default`] mean root.
    pub fn new(origin: &str, mount: &str) -> Result<Self, WriteError> {
        let mut base = Url::parse(origin).map_err(|_| invalid())?;
        validate_url(&base)?;
        let mount = if mount.is_empty() { "/" } else { mount };
        if base.path() != "/"
            || base.query().is_some()
            || base.fragment().is_some()
            || !mount.starts_with('/')
            || mount.starts_with("//")
            || mount.contains(['\\', '?', '#', '%'])
            || mount.chars().any(char::is_control)
            || mount.split('/').any(|p| p == "." || p == "..")
        {
            return Err(invalid());
        }
        base.set_path(&format!("{}/", mount.trim_end_matches('/')));
        Ok(Self {
            allowed_resources: vec![base.origin()],
            base,
            asset_path: None,
        })
    }
    /// Accept managed public asset URLs under `path`, a path from the origin
    /// root where a static host serves the published files in place of this
    /// application. Those URLs arrive complete and do not gain the mount.
    pub fn allow_asset_path(mut self, path: &str) -> Result<Self, WriteError> {
        if !path.starts_with('/')
            || path.starts_with("//")
            || path.contains(['\\', '?', '#'])
            || path.chars().any(char::is_control)
            || path.split('/').any(|p| p == "." || p == "..")
        {
            return Err(invalid());
        }
        // Stored the way the URL parser writes a path, because that is what
        // a candidate URL's path is compared against: a prefix with spaces or
        // non-ASCII characters is percent-encoded on both sides.
        let mut normalized = self.base.clone();
        normalized.set_path(&format!("{}/", path.trim_end_matches('/')));
        self.asset_path = Some(normalized.path().to_owned());
        Ok(self)
    }
    pub fn allow_resource_origin(mut self, origin: &str) -> Result<Self, WriteError> {
        let url = Url::parse(origin).map_err(|_| invalid())?;
        validate_url(&url)?;
        if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
            return Err(invalid());
        }
        self.allowed_resources.push(url.origin());
        Ok(self)
    }
    fn resolve(&self, value: &str, resource: bool) -> Result<String, WriteError> {
        text(value)?;
        if value.trim() != value
            || value.contains('\\')
            || value.starts_with("//")
            || value.chars().any(char::is_control)
            || proa_html_policy::has_dangerous_url_scheme(value)
        {
            return Err(invalid());
        }
        if value.starts_with("public/") {
            // Resolved as a relative URL this would name a file that the
            // server does not serve under that path, and the page would ship
            // a broken link with no error anywhere.
            return Err(WriteError::render(format!(
                "`{value}` is a managed public asset path, not a URL: pass `cx.url(\"{value}\")` to resolve it (or write `/{value}` if you mean an application route)"
            )));
        }
        let absolute = Url::parse(value).is_ok();
        let mut hosted = false;
        let url = if absolute {
            Url::parse(value).map_err(|_| invalid())?
        } else {
            let relative = value.trim_start_matches('/');
            if let Some(url) = self.hosted_public_asset(value, relative) {
                hosted = true;
                url
            } else {
                match self.mounted_public_asset(value, relative) {
                    Some(url) => url,
                    None => self.base.join(relative).map_err(|_| invalid())?,
                }
            }
        };
        validate_url(&url)?;
        // A file on the static host is on this origin but outside the mount.
        if !absolute
            && (url.origin() != self.base.origin()
                || !(hosted || url.path().starts_with(self.base.path())))
        {
            return Err(invalid());
        }
        if resource && !self.allowed_resources.contains(&url.origin()) {
            return Err(invalid());
        }
        let value: String = url.into();
        text(&value)?;
        Ok(value)
    }
}
// Mirrors the two directories under `proa_assets::PUBLIC_ROUTE`, which this
// crate cannot name.
const PUBLIC_ASSETS: [&str; 2] = ["_proa/immutable/", "_proa/mutable/"];

impl HeadUrlPolicy {
    /// A managed public asset URL on the static host configured with
    /// [`allow_asset_path`](Self::allow_asset_path). Like a mounted one it is
    /// already complete, and it must not gain the mount.
    fn hosted_public_asset(&self, value: &str, relative: &str) -> Option<Url> {
        let asset_path = self.asset_path.as_deref()?;
        if !value.starts_with('/') {
            return None;
        }
        let mut origin = self.base.clone();
        origin.set_path("/");
        let url = origin.join(relative).ok()?;
        url.path()
            .strip_prefix(asset_path)
            .is_some_and(|rest| PUBLIC_ASSETS.iter().any(|prefix| rest.starts_with(prefix)))
            .then_some(url)
    }

    /// A managed public asset URL that already carries this mount.
    ///
    /// Every other application path is written without the mount and gains it
    /// here. Public asset URLs are the exception: the server prepares them
    /// complete, with the deployment prefix, because templates emit them as
    /// they are. Joining one to the mount again would repeat the prefix, which
    /// only shows up once a site is deployed under a subpath. Both sides are
    /// compared after URL normalization so an escaped mount still matches.
    fn mounted_public_asset(&self, value: &str, relative: &str) -> Option<Url> {
        let mount = self.base.path();
        if mount == "/"
            || !value.starts_with('/')
            || !PUBLIC_ASSETS.iter().any(|prefix| value.contains(prefix))
        {
            return None;
        }
        let mut origin = self.base.clone();
        origin.set_path("/");
        let url = origin.join(relative).ok()?;
        url.path()
            .strip_prefix(mount)
            .is_some_and(|rest| PUBLIC_ASSETS.iter().any(|prefix| rest.starts_with(prefix)))
            .then_some(url)
    }
}
fn validate_url(url: &Url) -> Result<(), WriteError> {
    if !matches!(url.scheme(), "https" | "http")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        Err(invalid())
    } else {
        Ok(())
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResourceFamily {
    Module,
    Stylesheet,
}
#[derive(Clone)]
struct Resource {
    family: ResourceFamily,
    key: Arc<dyn Any + Send + Sync>,
    href: Option<Arc<str>>,
}
/// Fully validated inputs, ready for an infallible commit under the head lock.
pub(crate) struct PreparedMetadata {
    title: HeadValue<(HeadText, bool)>,
    description: HeadValue<HeadText>,
    title_template: HeadValue<HeadText>,
    canonical: HeadValue<Arc<str>>,
    graph: HeadValue<OpenGraph>,
    extended: PreparedExtended,
}

#[derive(Default, Clone)]
pub struct HeadFields {
    pub(crate) title: Option<HeadText>,
    template: Option<HeadText>,
    ancestor_template: Option<HeadText>,
    title_template: Option<HeadText>,
    graph: OpenGraph,
    canonical: Option<Arc<str>>,
    meta: Vec<(Arc<str>, Option<HeadText>)>,
    resources: Vec<Resource>,
    extended: Option<Arc<ExtendedHead>>,
}
impl HeadFields {
    #[inline(always)]
    pub(crate) fn prepare_metadata(
        &self,
        metadata: &mut HeadMetadata,
        policy: Option<&HeadUrlPolicy>,
    ) -> Result<PreparedMetadata, WriteError> {
        let title = std::mem::take(&mut metadata.title).try_map(|value| {
            let (value, absolute) = match value {
                HeadTitle::Text(value) => (value, false),
                HeadTitle::Absolute(value) => (value, true),
            };
            text(&value)?;
            Ok((HeadText::from(value), absolute))
        })?;
        let description = std::mem::take(&mut metadata.description).try_map(|value| {
            text(&value)?;
            Ok(HeadText::from(value))
        })?;
        let title_template = std::mem::take(&mut metadata.title_template).try_map(|value| {
            text(&value)?;
            if value.matches("%s").count() != 1 {
                return Err(invalid());
            }
            Ok(HeadText::from(value))
        })?;
        let canonical = std::mem::take(&mut metadata.canonical).try_map(|value| {
            policy
                .ok_or_else(missing_url_policy)?
                .resolve(&value, false)
                .map(Arc::from)
        })?;
        let graph = std::mem::take(&mut metadata.open_graph)
            .try_map(|patch| self.prepare_graph(patch, policy))?;
        let extended = self.prepare_extended(metadata, policy)?;
        let description_slot = usize::from(
            matches!(description, HeadValue::Set(_))
                && !self
                    .meta
                    .iter()
                    .any(|slot| slot.0.eq_ignore_ascii_case("description")),
        );
        self.check_extended_slots(&extended, description_slot)?;
        Ok(PreparedMetadata {
            title,
            description,
            title_template,
            canonical,
            graph,
            extended,
        })
    }

    #[inline(always)]
    pub(crate) fn apply_metadata(&mut self, metadata: PreparedMetadata) {
        match metadata.title {
            HeadValue::Inherit => {}
            HeadValue::Set((title, absolute)) => {
                self.title = Some(title);
                self.title_template = if absolute {
                    None
                } else {
                    self.ancestor_template.clone()
                };
            }
            HeadValue::Clear => {
                self.title = None;
                self.title_template = None;
            }
        }
        match metadata.description {
            HeadValue::Inherit => {}
            HeadValue::Set(description) => {
                self.apply_named("description".into(), Some(description))
            }
            HeadValue::Clear => {
                if let Some(slot) = self
                    .meta
                    .iter_mut()
                    .find(|s| s.0.eq_ignore_ascii_case("description"))
                {
                    slot.1 = None;
                }
            }
        }
        metadata.title_template.apply(&mut self.template);
        metadata.canonical.apply(&mut self.canonical);
        match metadata.graph {
            HeadValue::Inherit => {}
            HeadValue::Set(graph) => self.apply_graph(graph),
            HeadValue::Clear => self.graph = OpenGraph::default(),
        }
        self.apply_extended(metadata.extended);
    }

    fn apply_named(&mut self, name: Cow<'static, str>, value: Option<HeadText>) {
        if let Some(slot) = self
            .meta
            .iter_mut()
            .find(|slot| slot.0.eq_ignore_ascii_case(&name))
        {
            slot.1 = value;
        } else {
            // proa-perf-ok: metadata slots are allocated only during head preparation.
            self.meta.push((Arc::from(name.as_ref()), value));
        }
    }

    pub fn meta(&mut self, name: &str, value: Option<Cow<'static, str>>) -> Result<(), WriteError> {
        text(name)?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
        {
            return Err(invalid());
        }
        if let Some(v) = &value {
            text(v)?;
        }
        if let Some(slot) = self
            .meta
            .iter_mut()
            .find(|s| s.0.eq_ignore_ascii_case(name))
        {
            slot.1 = value.map(HeadText::from);
        } else {
            if self.meta.len() + self.resources.len() + self.extended_slots_after_named(name)
                >= SLOT_LIMIT
            {
                return Err(invalid());
            }
            self.meta
                .push((name.to_ascii_lowercase().into(), value.map(HeadText::from)));
        }
        Ok(())
    }
    pub fn canonical(&mut self, policy: &HeadUrlPolicy, value: &str) -> Result<(), WriteError> {
        let url = policy.resolve(value, false)?;
        self.canonical = Some(url.into());
        Ok(())
    }
    pub fn resource<K: Eq + Send + Sync + 'static>(
        &mut self,
        policy: &HeadUrlPolicy,
        family: ResourceFamily,
        key: K,
        value: Option<&str>,
    ) -> Result<(), WriteError> {
        // Validate before touching the old value or reserving a new ordering slot.
        let href = value
            .map(|v| policy.resolve(v, true).map(Arc::from))
            .transpose()?;
        if let Some(slot) = self
            .resources
            .iter_mut()
            .find(|s| s.family == family && s.key.downcast_ref::<K>() == Some(&key))
        {
            slot.href = href;
        } else {
            if self.meta.len() + self.resources.len() + self.extended_slots() >= SLOT_LIMIT {
                return Err(invalid());
            }
            self.resources.push(Resource {
                family,
                key: Arc::new(key),
                href,
            });
        }
        Ok(())
    }
    pub fn write<B: WriteBuf>(
        &self,
        out: &mut B,
        nonce: Option<&CspNonce>,
    ) -> Result<(), WriteError> {
        if let Some(title) = &self.title {
            out.extend_static_str("<title>")?;
            self.write_title(out, title, false)?;
            out.extend_static_str("</title>")?;
        }
        for (name, value) in &self.meta {
            if let Some(value) = value {
                out.extend_static_str("<meta name=\"")?;
                escape_attr_value(out, name)?;
                out.extend_static_str("\" content=\"")?;
                escape_attr_value(out, value)?;
                out.extend_static_str("\">")?;
            }
        }
        if let Some(url) = &self.canonical {
            out.extend_static_str("<link rel=\"canonical\" href=\"")?;
            escape_attr_value(out, url)?;
            out.extend_static_str("\">")?;
        }
        self.write_graph(out)?;
        self.write_extended(out)?;
        for entry in &self.resources {
            if let Some(href) = &entry.href {
                match entry.family {
                    ResourceFamily::Module => {
                        out.extend_static_str("<script type=\"module\" src=\"")?
                    }
                    ResourceFamily::Stylesheet => {
                        out.extend_static_str("<link rel=\"stylesheet\" href=\"")?
                    }
                }
                escape_attr_value(out, href)?;
                out.extend_static_str("\"")?;
                if let Some(nonce) = nonce {
                    nonce.write_html_attr(out)?;
                }
                match entry.family {
                    ResourceFamily::Module => out.extend_static_str("></script>")?,
                    ResourceFamily::Stylesheet => out.extend_static_str(">")?,
                }
            }
        }
        Ok(())
    }
}

/// Static literals stay borrowed; owned values and shared defaults clone by Arc.
#[derive(Clone, Debug)]
pub(crate) enum HeadText {
    Static(&'static str),
    Shared(Arc<str>),
}
impl From<Cow<'static, str>> for HeadText {
    fn from(value: Cow<'static, str>) -> Self {
        match value {
            Cow::Borrowed(s) => Self::Static(s),
            Cow::<str>::Owned(s) => Self::Shared(s.into()),
        }
    }
}
impl std::ops::Deref for HeadText {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            Self::Static(s) => s,
            Self::Shared(s) => s,
        }
    }
}

/// A structured media replacement. Related properties always travel together.
#[derive(Clone, Debug)]
pub struct HeadMedia {
    url: HeadText,
    secure_url: Option<HeadText>,
    mime: Option<HeadText>,
    alt: Option<HeadText>,
    width: Option<u32>,
    height: Option<u32>,
}
impl HeadMedia {
    pub fn new(url: impl Into<Cow<'static, str>>) -> Self {
        Self {
            url: url.into().into(),
            secure_url: None,
            mime: None,
            alt: None,
            width: None,
            height: None,
        }
    }
    /// Construct media metadata from a URL or a `cx.url(...)` value, including
    /// a managed `public/...` asset. Prefer [`new`](Self::new) for a string
    /// literal, which is stored without copying.
    pub fn from_url(url: impl crate::TryIntoHeadUrl) -> Result<Self, WriteError> {
        Ok(Self::new(url.try_into_head_url()?.into()))
    }
    pub fn secure_url(mut self, value: impl Into<Cow<'static, str>>) -> Self {
        self.secure_url = Some(value.into().into());
        self
    }
    pub fn mime_type(mut self, value: impl Into<Cow<'static, str>>) -> Self {
        self.mime = Some(value.into().into());
        self
    }
    pub fn alt(mut self, value: impl Into<Cow<'static, str>>) -> Self {
        self.alt = Some(value.into().into());
        self
    }
    pub fn dimensions(mut self, width: u32, height: u32) -> Self {
        self.width = Some(width);
        self.height = Some(height);
        self
    }
    fn resolve(&mut self, policy: &HeadUrlPolicy) -> Result<(), WriteError> {
        self.url = Cow::<str>::Owned(policy.resolve(&self.url, false)?).into();
        if let Some(url) = &mut self.secure_url {
            let resolved = policy.resolve(url, false)?;
            if !resolved.starts_with("https://") {
                return Err(invalid());
            }
            *url = Cow::<str>::Owned(resolved).into();
        }
        for field in [&self.mime, &self.alt].into_iter().flatten() {
            text(field)?;
        }
        if self.width == Some(0) || self.height == Some(0) {
            return Err(invalid());
        }
        Ok(())
    }
}

/// What [`HeadWriter::og_image`](crate::HeadWriter::og_image) accepts: a
/// described [`HeadMedia`], or any URL that implements
/// [`TryIntoHeadUrl`](crate::TryIntoHeadUrl), such as a `cx.url(...)` value.
pub trait TryIntoOgImage {
    fn try_into_og_image(self) -> Result<HeadMedia, WriteError>;
}

impl TryIntoOgImage for HeadMedia {
    fn try_into_og_image(self) -> Result<HeadMedia, WriteError> {
        Ok(self)
    }
}

impl<T: crate::TryIntoHeadUrl> TryIntoOgImage for T {
    fn try_into_og_image(self) -> Result<HeadMedia, WriteError> {
        HeadMedia::from_url(self)
    }
}

/// An atomic Open Graph field patch. Unset fields inherit; explicit clears do not
/// fall back. Lists replace whole inherited lists, including an empty list.
#[derive(Clone, Debug, Default)]
pub struct OpenGraph {
    enabled: Option<bool>,
    scalars: [Option<Option<HeadText>>; 7],
    locales: Option<Vec<HeadText>>,
    images: Option<Vec<HeadMedia>>,
    audio: Option<Vec<HeadMedia>>,
    video: Option<Vec<HeadMedia>>,
    article: Option<Option<Arc<crate::ArticleMetadata>>>,
}
const GRAPH_NAMES: [&str; 7] = [
    "og:title",
    "og:description",
    "og:url",
    "og:site_name",
    "og:determiner",
    "og:type",
    "og:locale",
];
macro_rules! graph_scalar {
    ($set:ident, $clear:ident, $n:literal) => {
        pub fn $set(mut self, value: impl Into<Cow<'static, str>>) -> Self {
            self.scalars[$n] = Some(Some(value.into().into()));
            self
        }
        pub fn $clear(mut self) -> Self {
            self.scalars[$n] = Some(None);
            self
        }
    };
}
impl OpenGraph {
    pub fn new() -> Self {
        Self {
            enabled: Some(true),
            ..Self::default()
        }
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = Some(enabled);
        self
    }
    graph_scalar!(title, clear_title, 0);
    graph_scalar!(description, clear_description, 1);
    graph_scalar!(url, clear_url, 2);
    graph_scalar!(site_name, clear_site_name, 3);
    graph_scalar!(determiner, clear_determiner, 4);
    graph_scalar!(kind, clear_kind, 5);
    graph_scalar!(locale, clear_locale, 6);
    /// Set article properties and select `og:type=article`.
    pub fn article(mut self, article: crate::ArticleMetadata) -> Self {
        self.article = Some(Some(Arc::new(article)));
        self.kind("article")
    }
    pub fn clear_article(mut self) -> Self {
        self.article = Some(None);
        self
    }
    pub fn images(mut self, values: impl IntoIterator<Item = HeadMedia>) -> Self {
        self.images = Some(values.into_iter().take(SLOT_LIMIT + 1).collect());
        self
    }
    pub fn audio(mut self, values: impl IntoIterator<Item = HeadMedia>) -> Self {
        self.audio = Some(values.into_iter().take(SLOT_LIMIT + 1).collect());
        self
    }
    pub fn video(mut self, values: impl IntoIterator<Item = HeadMedia>) -> Self {
        self.video = Some(values.into_iter().take(SLOT_LIMIT + 1).collect());
        self
    }
    pub fn alternate_locales<T: Into<Cow<'static, str>>>(
        mut self,
        values: impl IntoIterator<Item = T>,
    ) -> Self {
        self.locales = Some(
            values
                .into_iter()
                .take(SLOT_LIMIT + 1)
                .map(|v| v.into().into())
                .collect(),
        );
        self
    }
}
impl HeadFields {
    pub(crate) fn begin_hook(&mut self) {
        self.ancestor_template = self.template.clone();
    }
    pub(crate) fn set_title(
        &mut self,
        value: Option<Cow<'static, str>>,
        absolute: bool,
    ) -> Result<(), WriteError> {
        if let Some(value) = &value {
            text(value)?;
        }
        self.title = value.map(HeadText::from);
        self.title_template = if absolute {
            None
        } else {
            self.ancestor_template.clone()
        };
        Ok(())
    }
    pub(crate) fn set_template(
        &mut self,
        value: Option<Cow<'static, str>>,
    ) -> Result<(), WriteError> {
        if let Some(value) = &value {
            text(value)?;
            if value.matches("%s").count() != 1 {
                return Err(invalid());
            }
        }
        self.template = value.map(HeadText::from);
        Ok(())
    }
    pub(crate) fn clear_canonical(&mut self) {
        self.canonical = None;
    }
    pub(crate) fn graph(
        &mut self,
        patch: OpenGraph,
        policy: Option<&HeadUrlPolicy>,
    ) -> Result<(), WriteError> {
        let patch = self.prepare_graph(patch, policy)?;
        self.apply_graph(patch);
        Ok(())
    }
    fn prepare_graph(
        &self,
        mut patch: OpenGraph,
        policy: Option<&HeadUrlPolicy>,
    ) -> Result<OpenGraph, WriteError> {
        self.prepare_article(&mut patch, policy)?;
        for value in patch.scalars.iter().flatten().flatten() {
            text(value)?;
        }
        if let Some(Some(url)) = &mut patch.scalars[2] {
            *url = Cow::<str>::Owned(policy.ok_or_else(missing_url_policy)?.resolve(url, false)?)
                .into();
        }
        let mut count = patch.locales.as_ref().map_or(0, Vec::len);
        for list in [&mut patch.images, &mut patch.audio, &mut patch.video]
            .into_iter()
            .flatten()
        {
            count += list.len();
            if count > SLOT_LIMIT {
                return Err(invalid());
            }
            for media in list {
                media.resolve(policy.ok_or_else(missing_url_policy)?)?;
            }
        }
        if count > SLOT_LIMIT {
            return Err(invalid());
        }
        if let Some(locales) = &patch.locales {
            for value in locales {
                text(value)?;
            }
        }
        let retained = patch
            .locales
            .as_ref()
            .or(self.graph.locales.as_ref())
            .map_or(0, Vec::len)
            + patch
                .images
                .as_ref()
                .or(self.graph.images.as_ref())
                .map_or(0, Vec::len)
            + patch
                .audio
                .as_ref()
                .or(self.graph.audio.as_ref())
                .map_or(0, Vec::len)
            + patch
                .video
                .as_ref()
                .or(self.graph.video.as_ref())
                .map_or(0, Vec::len);
        let article = patch
            .article
            .as_ref()
            .or(self.graph.article.as_ref())
            .and_then(|v| v.as_ref())
            .map_or(0, |article| {
                article.authors.len()
                    + article.tags.len()
                    + [
                        &article.published_time,
                        &article.modified_time,
                        &article.expiration_time,
                        &article.section,
                    ]
                    .into_iter()
                    .filter(|v| v.is_some())
                    .count()
            });
        if retained + article > SLOT_LIMIT {
            return Err(invalid());
        }
        Ok(patch)
    }
    fn apply_graph(&mut self, patch: OpenGraph) {
        if let Some(value) = patch.enabled {
            self.graph.enabled = Some(value);
        }
        for (old, new) in self.graph.scalars.iter_mut().zip(patch.scalars) {
            if new.is_some() {
                *old = new;
            }
        }
        if patch.locales.is_some() {
            self.graph.locales = patch.locales;
        }
        if patch.images.is_some() {
            self.graph.images = patch.images;
        }
        if patch.audio.is_some() {
            self.graph.audio = patch.audio;
        }
        if patch.video.is_some() {
            self.graph.video = patch.video;
        }
        if patch.article.is_some() {
            self.graph.article = patch.article;
        }
    }
    pub(crate) fn resolved_title(&self) -> Option<String> {
        self.title.as_ref().map(|title| match &self.title_template {
            Some(template) => template.replacen("%s", title, 1),
            None => title.to_string(),
        })
    }
    fn write_title<B: WriteBuf>(
        &self,
        out: &mut B,
        value: &str,
        attribute: bool,
    ) -> Result<(), WriteError> {
        let mut escape = |value: &str| {
            if attribute {
                escape_attr_value(out, value)
            } else {
                escape_text(out, value, ContentMode::Html)
            }
        };
        if let Some(template) = &self.title_template {
            let (before, after) = template.split_once("%s").expect("validated template");
            escape(before)?;
            escape(value)?;
            escape(after)
        } else {
            escape(value)
        }
    }
    fn write_graph<B: WriteBuf>(&self, out: &mut B) -> Result<(), WriteError> {
        if self.graph.enabled != Some(true) {
            return Ok(());
        }
        for (i, (name, value)) in GRAPH_NAMES.iter().zip(&self.graph.scalars).enumerate() {
            let fallback = match i {
                0 => self.title.as_deref(),
                1 => self
                    .meta
                    .iter()
                    .find(|(n, _)| n.as_ref() == "description")
                    .and_then(|(_, v)| v.as_deref()),
                2 => self.canonical.as_deref(),
                _ => None,
            };
            let selected = match value {
                Some(value) => value.as_deref(),
                None => fallback,
            };
            if let Some(selected) = selected {
                if i == 0 && value.is_none() {
                    out.extend_static_str("<meta property=\"og:title\" content=\"")?;
                    self.write_title(out, selected, true)?;
                    out.extend_static_str("\">")?;
                } else {
                    property(out, name, selected)?;
                }
            }
        }
        self.write_article(out)?;
        if let Some(locales) = &self.graph.locales {
            for value in locales {
                property(out, "og:locale:alternate", value)?;
            }
        }
        for (family, list) in [
            ("og:image", &self.graph.images),
            ("og:audio", &self.graph.audio),
            ("og:video", &self.graph.video),
        ] {
            if let Some(list) = list {
                for media in list {
                    property(out, family, &media.url)?;
                    for (suffix, value) in [
                        (":secure_url", &media.secure_url),
                        (":type", &media.mime),
                        (":alt", &media.alt),
                    ] {
                        if let Some(value) = value {
                            property_parts(out, family, suffix, value)?;
                        }
                    }
                    for (suffix, value) in [(":width", media.width), (":height", media.height)] {
                        if let Some(value) = value {
                            let mut number = itoa_lut::Buffer::new();
                            property_parts(out, family, suffix, number.format(value))?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
fn property<B: WriteBuf>(out: &mut B, name: &str, value: &str) -> Result<(), WriteError> {
    property_parts(out, name, "", value)
}
fn property_parts<B: WriteBuf>(
    out: &mut B,
    name: &str,
    suffix: &str,
    value: &str,
) -> Result<(), WriteError> {
    out.extend_static_str("<meta property=\"")?;
    escape_attr_value(out, name)?;
    escape_attr_value(out, suffix)?;
    out.extend_static_str("\" content=\"")?;
    escape_attr_value(out, value)?;
    out.extend_static_str("\">")
}

#[cfg(test)]
mod url_policy_tests {
    use super::HeadUrlPolicy;

    #[test]
    fn only_a_mounted_public_asset_url_skips_the_mount() {
        let policy = HeadUrlPolicy::new("https://shop.example", "/apps/demo").unwrap();
        let resolve = |value: &str| policy.resolve(value, false);

        assert_eq!(
            resolve("/apps/demo/_proa/immutable/og.1234abcd.png?v=2#x").unwrap(),
            "https://shop.example/apps/demo/_proa/immutable/og.1234abcd.png?v=2#x"
        );
        // Every other application path is unprefixed by contract, including
        // one that merely resembles the mount or mentions the asset route.
        for (path, expected) in [
            ("/products", "/apps/demo/products"),
            ("/apps/demo/products", "/apps/demo/apps/demo/products"),
            (
                "/_proa/immutable/og.png",
                "/apps/demo/_proa/immutable/og.png",
            ),
            (
                "/docs/_proa/immutable/og.png",
                "/apps/demo/docs/_proa/immutable/og.png",
            ),
            (
                "_proa/immutable/og.png",
                "/apps/demo/_proa/immutable/og.png",
            ),
        ] {
            assert_eq!(
                resolve(path).unwrap(),
                format!("https://shop.example{expected}"),
                "{path}"
            );
        }
        // Dot segments are judged after normalization, so a path dressed up
        // as a mounted asset cannot use the exception to leave the mount: it
        // is treated like any other application path, or refused.
        assert_eq!(
            resolve("/apps/demo/_proa/immutable/../../../admin").unwrap(),
            "https://shop.example/apps/demo/apps/admin"
        );
        assert!(resolve("/apps/demo/_proa/immutable/../../../../../../../etc").is_err());
    }

    #[test]
    fn a_mount_the_url_parser_escapes_still_matches_its_asset_urls() {
        // The policy stores `/apps/%7Bteam%7D/`; the server prepares asset
        // URLs from the mount as configured.
        let policy = HeadUrlPolicy::new("https://shop.example", "/apps/{team}").unwrap();
        assert_eq!(
            policy
                .resolve("/apps/{team}/_proa/immutable/og.png", false)
                .unwrap(),
            "https://shop.example/apps/%7Bteam%7D/_proa/immutable/og.png"
        );
    }

    #[test]
    fn assets_on_a_same_origin_static_host_keep_their_path_under_a_mount() {
        let policy = HeadUrlPolicy::new("https://shop.example", "/shop")
            .unwrap()
            .allow_asset_path("/static-host/")
            .unwrap();
        for resource in [false, true] {
            assert_eq!(
                policy
                    .resolve(
                        "/static-host/_proa/immutable/og.0123456789abcdef.png?v=2",
                        resource
                    )
                    .unwrap(),
                "https://shop.example/static-host/_proa/immutable/og.0123456789abcdef.png?v=2"
            );
        }
        // Only published files live there. Any other path is an application
        // route and gains the mount, and nothing escapes through `..`.
        assert_eq!(
            policy.resolve("/static-host/pricing", false).unwrap(),
            "https://shop.example/shop/static-host/pricing"
        );
        assert_eq!(
            policy
                .resolve("/static-host/_proa/immutable/../../../admin", false)
                .unwrap(),
            "https://shop.example/shop/admin"
        );
        // A prefix the URL parser escapes still matches its asset URLs,
        // written either way.
        let escaped = HeadUrlPolicy::new("https://shop.example", "/shop")
            .unwrap()
            .allow_asset_path("/cdn/日本語 a")
            .unwrap();
        for written in [
            "/cdn/日本語 a/_proa/immutable/og.png",
            "/cdn/%E6%97%A5%E6%9C%AC%E8%AA%9E%20a/_proa/immutable/og.png",
        ] {
            assert_eq!(
                escaped.resolve(written, true).unwrap(),
                "https://shop.example/cdn/%E6%97%A5%E6%9C%AC%E8%AA%9E%20a/_proa/immutable/og.png",
                "{written}"
            );
        }
        // Without the setting the same URL is an application path.
        let plain = HeadUrlPolicy::new("https://shop.example", "/shop").unwrap();
        assert_eq!(
            plain
                .resolve("/static-host/_proa/immutable/og.png", false)
                .unwrap(),
            "https://shop.example/shop/static-host/_proa/immutable/og.png"
        );
        assert!(HeadUrlPolicy::new("https://shop.example", "/shop")
            .unwrap()
            .allow_asset_path("//cdn.example")
            .is_err());
    }

    #[test]
    fn the_origin_root_needs_no_special_case() {
        let policy = HeadUrlPolicy::new("https://shop.example", "/").unwrap();
        assert_eq!(
            policy.resolve("/_proa/immutable/og.png", false).unwrap(),
            "https://shop.example/_proa/immutable/og.png"
        );
    }

    #[test]
    fn empty_mount_from_default_base_path_normalizes_to_root() {
        let base_path = crate::BasePath::default();
        let policy = HeadUrlPolicy::new("https://shop.example", base_path.as_str()).unwrap();
        assert_eq!(
            policy.resolve("/issues/42", false).unwrap(),
            "https://shop.example/issues/42"
        );
        for invalid in [
            "relative",
            "//other.example",
            "/../other",
            "/%2f",
            "/?token",
            "/#docs",
        ] {
            assert!(
                HeadUrlPolicy::new("https://shop.example", invalid).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn missing_url_policy_explains_how_to_configure_head_urls() {
        use crate::{HeadConfig, HeadMedia, HeadMetadata, OpenGraph, Twitter, TwitterCard};

        let assert_missing = |err: crate::WriteError, label: &str| {
            let msg = err.to_string();
            assert!(
                msg.contains("missing trusted URL policy")
                    && msg.contains(".with_urls(HeadUrlPolicy::new(")
                    && msg.contains("before `.with_defaults(...)`"),
                "{label}: unexpected error: {msg}"
            );
        };

        assert_missing(
            HeadConfig::default()
                .with_defaults(|head| head.canonical("/issues"))
                .unwrap_err(),
            "canonical",
        );
        assert_missing(
            HeadConfig::default()
                .with_defaults(|head| head.og_image("/og.png"))
                .unwrap_err(),
            "og_image",
        );
        assert_missing(
            HeadConfig::default()
                .with_defaults(|head| head.open_graph(OpenGraph::new().url("/issues")))
                .unwrap_err(),
            "open_graph.url",
        );
        assert_missing(
            HeadConfig::default()
                .with_defaults(|head| {
                    head.metadata(HeadMetadata {
                        twitter: Twitter::new()
                            .card(TwitterCard::SummaryLargeImage)
                            .image(HeadMedia::new("/twitter.png"))
                            .into(),
                        ..Default::default()
                    })
                })
                .unwrap_err(),
            "twitter.image",
        );
        assert_missing(
            HeadConfig::default()
                .with_defaults(|head| head.icon("/favicon.svg"))
                .unwrap_err(),
            "icon",
        );
        assert_missing(
            HeadConfig::default()
                .with_defaults(|head| head.stylesheet("app", "/app.css"))
                .unwrap_err(),
            "stylesheet",
        );
    }
}
