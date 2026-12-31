// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Render-time boundary for one component occurrence selected by the linker.
//!
//! The same authored component body can appear as pure SSR, as the root of a
//! browser owner, or as a fused member of another owner. Keeping that decision
//! in one renderable wrapper lets the proc macro preserve a single anonymous
//! `html_sync!` / `html!` value type instead of cloning the authored body into
//! three branches.

use core::future::Future;

use proa_core::{
    shared::attr_value::AttrValue, CspNonce, DataLoader, RenderOutcome,
    RsjsLinkedProviderOccurrenceKey, WebContext, WebRender, WebRenderSync, WriteBuf, WriteError,
};

use crate::component_abi::LinkedRenderSitePlan;

/// Occurrence-aware hydration-marker attribute.
///
/// A reusable component definition may participate in a browser owner at one
/// linked site and remain pure SSR at another. The server program is shared
/// between those occurrences, so marker emission must consult the exact linked
/// site instead of being fixed at definition compile time.
#[doc(hidden)]
pub struct LinkedMarkerAttr<T> {
    value: Option<T>,
}

impl<T> LinkedMarkerAttr<T> {
    /// Retain `value` only when this concrete occurrence belongs to an owner.
    #[doc(hidden)]
    pub fn new(site: &LinkedRenderSitePlan, value: T) -> Self {
        Self {
            value: if site.owner_id.is_some() {
                Some(value)
            } else {
                None
            },
        }
    }

    /// Construct `value` only when this concrete occurrence belongs to an owner.
    #[doc(hidden)]
    pub fn from_fn<F>(site: &LinkedRenderSitePlan, value: F) -> Self
    where
        F: FnOnce() -> T,
    {
        Self {
            value: site.owner_id.is_some().then(value),
        }
    }
}

impl<T: AttrValue> AttrValue for LinkedMarkerAttr<T> {
    #[inline(always)]
    fn should_render(&self) -> bool {
        self.value.as_ref().is_some_and(AttrValue::should_render)
    }

    #[inline(always)]
    fn is_boolean_attr(&self) -> bool {
        self.value.as_ref().is_some_and(AttrValue::is_boolean_attr)
    }

    #[inline(always)]
    fn url_str(&self) -> Option<&str> {
        self.value.as_ref().and_then(AttrValue::url_str)
    }

    #[inline(always)]
    fn render_attr_value<B: WriteBuf, L: DataLoader>(
        &self,
        cx: &mut WebContext<L, B>,
    ) -> Result<(), WriteError> {
        match self.value.as_ref() {
            Some(value) => value.render_attr_value(cx),
            None => Ok(()),
        }
    }

    // Delegate the whole attribute so name-dependent rendering (including
    // explicit ARIA states) survives the occurrence check.
    #[inline(always)]
    fn render_attr<B: WriteBuf, L: DataLoader>(
        &self,
        name_prefix: &'static str,
        name_bool: &'static str,
        cx: &mut WebContext<L, B>,
    ) -> Result<(), WriteError> {
        match self.value.as_ref() {
            Some(value) => value.render_attr(name_prefix, name_bool, cx),
            None => Ok(()),
        }
    }

    #[inline(always)]
    fn render_url_attr<B: WriteBuf, L: DataLoader>(
        &self,
        name_prefix: &'static str,
        name_bool: &'static str,
        cx: &mut WebContext<L, B>,
    ) -> Result<(), WriteError> {
        match self.value.as_ref() {
            Some(value) => value.render_url_attr(name_prefix, name_bool, cx),
            None => Ok(()),
        }
    }
}

/// Build one browser-owner-only value without evaluating its factory for a
/// pure-SSR occurrence.
///
/// The returned [`Option`] is inline storage. This helper adds no allocation;
/// any allocation performed by `value` happens only for an active owner.
#[doc(hidden)]
pub fn linked_owner_value<T, F>(
    site: &LinkedRenderSitePlan,
    value: F,
) -> Result<Option<T>, WriteError>
where
    F: FnOnce() -> Result<T, WriteError>,
{
    if linked_site_is_active(site)? {
        value().map(Some)
    } else {
        Ok(None)
    }
}

/// Occurrence-aware child carrier for a compiler-recognized
/// `SharedStateProvider`.
///
/// The provider itself enters its response-local scope before rendering this
/// value. This wrapper tags that just-entered binding with the exact final-plan
/// provider occurrence, renders the child without adding DOM, and removes the
/// tag on success, error, or unwind. The owned guard remains live across async
/// suspension.
#[doc(hidden)]
pub struct LinkedSharedStateProviderChildren<C> {
    child: C,
    occurrence: RsjsLinkedProviderOccurrenceKey,
}

impl<C> LinkedSharedStateProviderChildren<C> {
    /// Wrap provider children with their exact final-plan occurrence.
    #[doc(hidden)]
    pub const fn new(
        child: C,
        scope_id: [u8; 32],
        host_candidate_id: u64,
        provider_site_id: u32,
    ) -> Self {
        Self {
            child,
            occurrence: RsjsLinkedProviderOccurrenceKey::new(
                scope_id,
                host_candidate_id,
                provider_site_id,
            ),
        }
    }
}

impl<C, L, B> WebRenderSync<L, B> for LinkedSharedStateProviderChildren<C>
where
    C: WebRenderSync<L, B>,
    B: WriteBuf,
    L: DataLoader,
{
    #[inline]
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let _linked_provider = cx.rsjs_shared_state_tag_linked_provider(self.occurrence)?;
        self.child.render(cx)
    }
}

impl<C, L, B> WebRender<L, B> for LinkedSharedStateProviderChildren<C>
where
    C: WebRender<L, B>,
    B: WriteBuf,
    L: DataLoader,
{
    #[inline]
    fn render(
        self,
        cx: &mut WebContext<L, B>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let _linked_provider = cx.rsjs_shared_state_tag_linked_provider(self.occurrence)?;
            self.child.render(cx).resolve().await
        })
    }
}

/// Occurrence-aware carrier for a standalone reactive text slot.
///
/// Hydrated owners need the `<span data-rsjs-bind="...">` lookup host. A
/// pure-SSR occurrence renders the exact value directly, without introducing a
/// compiler-only element into the authored DOM.
#[doc(hidden)]
pub struct LinkedTextBinding<T> {
    child: T,
    site: &'static LinkedRenderSitePlan,
    marker: &'static str,
}

impl<T> LinkedTextBinding<T> {
    /// Wrap one text-binding value with its exact final-plan occurrence.
    #[doc(hidden)]
    pub const fn new(child: T, site: &'static LinkedRenderSitePlan, marker: &'static str) -> Self {
        Self {
            child,
            site,
            marker,
        }
    }
}

impl<T, L, B> WebRenderSync<L, B> for LinkedTextBinding<T>
where
    T: WebRenderSync<L, B>,
    B: WriteBuf,
    L: DataLoader,
{
    #[inline]
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let Self {
            child,
            site,
            marker,
        } = self;
        if !linked_site_is_active(site)? {
            return child.render(cx);
        }

        write_text_binding_prefix(marker, cx)?;
        child.render(cx)?;
        cx.out.extend_static_str("</span>")
    }
}

/// The wire format doesn't distinguish `String` from `&str` or `Vec<T>`
/// from `&[T]`. Let the Rust parameter select the ownership it needs,
/// keeping the element type and integer widths unchanged.
#[doc(hidden)]
pub trait HelperArgument<T> {
    fn helper_argument(self) -> T;
}

// An authored temporary, unlike a signal snapshot, can move straight
// into the callee. Keep it alive until the call for borrowed parameters.
impl<T> HelperArgument<T> for &mut Option<T> {
    fn helper_argument(self) -> T {
        self.take().expect("fresh helper argument")
    }
}

impl<'a> HelperArgument<&'a str> for &'a mut Option<String> {
    fn helper_argument(self) -> &'a str {
        self.as_deref().expect("fresh helper argument")
    }
}

impl<'a, T> HelperArgument<&'a [T]> for &'a mut Option<Vec<T>> {
    fn helper_argument(self) -> &'a [T] {
        self.as_deref().expect("fresh helper argument")
    }
}

impl<'a, T> HelperArgument<&'a [T]> for &'a Vec<T> {
    fn helper_argument(self) -> &'a [T] {
        self.as_slice()
    }
}

impl<'a, T> HelperArgument<&'a [T]> for &&'a Vec<T> {
    fn helper_argument(self) -> &'a [T] {
        self.as_slice()
    }
}

// The same ownership choice applies when the input can be absent.
// Borrow the inner text for a slice parameter, keeping a computed
// conditional alive through the call and leaving memo seeds untouched.
impl<'a> HelperArgument<Option<&'a str>> for &'a mut Option<Option<String>> {
    fn helper_argument(self) -> Option<&'a str> {
        self.as_ref().expect("fresh helper argument").as_deref()
    }
}

impl<'a> HelperArgument<Option<&'a str>> for &'a Option<String> {
    fn helper_argument(self) -> Option<&'a str> {
        self.as_deref()
    }
}

// An inbound field alias is already borrowed by the signal initializer.
impl<'a> HelperArgument<Option<&'a str>> for &&'a Option<String> {
    fn helper_argument(self) -> Option<&'a str> {
        self.as_deref()
    }
}

impl HelperArgument<Option<String>> for &Option<&str> {
    fn helper_argument(self) -> Option<String> {
        self.map(str::to_owned)
    }
}

impl HelperArgument<Option<String>> for &&Option<&str> {
    fn helper_argument(self) -> Option<String> {
        self.map(str::to_owned)
    }
}

// Some server fallbacks are borrowed strings. Reuse an owned
// intermediate when the parameter is String, or lend either as &str.
impl HelperArgument<String> for &mut std::borrow::Cow<'_, str> {
    fn helper_argument(self) -> String {
        std::mem::take(self).into_owned()
    }
}

impl<'a> HelperArgument<&'a str> for &'a mut std::borrow::Cow<'_, str> {
    fn helper_argument(self) -> &'a str {
        self
    }
}

impl<T: Clone> HelperArgument<T> for &T {
    fn helper_argument(self) -> T {
        self.clone()
    }
}

impl<T: Clone> HelperArgument<T> for &&T {
    fn helper_argument(self) -> T {
        (*self).clone()
    }
}

impl HelperArgument<String> for &&str {
    fn helper_argument(self) -> String {
        (*self).to_owned()
    }
}

impl<'a> HelperArgument<&'a str> for &'a String {
    fn helper_argument(self) -> &'a str {
        self.as_str()
    }
}

impl<'a> HelperArgument<&'a str> for &&'a String {
    fn helper_argument(self) -> &'a str {
        self.as_str()
    }
}

/// Let rustc select the borrowed form of a linked memo result. Rust knows
/// the helper signature before the proc macro does. Returning ordinary
/// values keeps text, attributes and optional values on their usual paths.
#[doc(hidden)]
pub trait BorrowText<'a> {
    type Output;
    fn borrow_text(&'a self) -> Self::Output;
    fn borrow_attr(&'a self) -> impl AttrValue;
}

impl<'a> BorrowText<'a> for str {
    type Output = &'a str;
    fn borrow_text(&'a self) -> Self::Output {
        self
    }
    fn borrow_attr(&'a self) -> impl AttrValue {
        self
    }
}

impl<'a, T: BorrowText<'a> + ?Sized> BorrowText<'a> for &T {
    type Output = T::Output;
    fn borrow_text(&'a self) -> Self::Output {
        (**self).borrow_text()
    }
    fn borrow_attr(&'a self) -> impl AttrValue {
        (**self).borrow_attr()
    }
}

impl<'a> BorrowText<'a> for String {
    type Output = &'a str;
    fn borrow_text(&'a self) -> Self::Output {
        self.as_str()
    }
    fn borrow_attr(&'a self) -> impl AttrValue {
        self.as_str()
    }
}

impl<'a> BorrowText<'a> for std::borrow::Cow<'_, str> {
    type Output = &'a str;
    fn borrow_text(&'a self) -> Self::Output {
        self.as_ref()
    }
    fn borrow_attr(&'a self) -> impl AttrValue {
        self.as_ref()
    }
}

impl<'a, T: BorrowText<'a> + 'a> BorrowText<'a> for Option<T> {
    type Output = Option<T::Output>;
    fn borrow_text(&'a self) -> Self::Output {
        self.as_ref().map(BorrowText::borrow_text)
    }
    fn borrow_attr(&'a self) -> impl AttrValue {
        LinkedMarkerAttr {
            value: self.as_ref().map(BorrowText::borrow_attr),
        }
    }
}

macro_rules! copy_text {
    ($($ty:ty),* $(,)?) => {
        $(
            impl<'a> BorrowText<'a> for $ty {
                type Output = Self;
                fn borrow_text(&'a self) -> Self { *self }
                fn borrow_attr(&'a self) -> impl AttrValue {
                    // Non-boolean attributes stringify false, e.g. aria-expanded.
                    proa_core::shared::attr_value::display_attr(*self)
                }
            }
        )*
    };
}
copy_text!(bool, i8, i16, i32, i64, u8, u16, u32, u64, isize, usize, f32, f64);

impl<T, L, B> WebRender<L, B> for LinkedTextBinding<T>
where
    T: WebRender<L, B>,
    B: WriteBuf,
    L: DataLoader,
{
    #[inline]
    fn render(
        self,
        cx: &mut WebContext<L, B>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let Self {
                child,
                site,
                marker,
            } = self;
            if !linked_site_is_active(site)? {
                return child.render(cx).resolve().await;
            }

            write_text_binding_prefix(marker, cx)?;
            child.render(cx).resolve().await?;
            cx.out.extend_static_str("</span>")
        })
    }
}

/// One compiler-selected render occurrence around an ordinary Proa child.
///
/// Pure-server sites render `child` byte-for-byte. Active sites emit one
/// inert wrapper and adjacent state records. Only the final owner root
/// publishes the owner asset; fused members merely expose their DOM and seeds
/// to that root module.
#[doc(hidden)]
pub struct LinkedRenderBoundary<'state, C> {
    child: C,
    site: &'static LinkedRenderSitePlan,
    signal_state: Option<&'state str>,
    query_state: Option<&'state str>,
    mutation_state: Option<&'state str>,
}

impl<'state, C> LinkedRenderBoundary<'state, C> {
    /// Wrap one authored render value with its exact final-plan occurrence.
    #[doc(hidden)]
    pub const fn new(
        child: C,
        site: &'static LinkedRenderSitePlan,
        signal_state: Option<&'state str>,
        query_state: Option<&'state str>,
        mutation_state: Option<&'state str>,
    ) -> Self {
        Self {
            child,
            site,
            signal_state,
            query_state,
            mutation_state,
        }
    }
}

impl<C, L, B> WebRenderSync<L, B> for LinkedRenderBoundary<'_, C>
where
    C: WebRenderSync<L, B>,
    B: WriteBuf,
    L: DataLoader,
{
    #[inline]
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let Self {
            child,
            site,
            signal_state,
            query_state,
            mutation_state,
        } = self;
        if !linked_site_is_active(site)? {
            return child.render(cx);
        }

        let signal_state = require_active_signal_state(signal_state)?;
        let nonce = write_prefix(site, cx)?;
        child.render(cx)?;
        write_suffix(
            site,
            signal_state,
            query_state,
            mutation_state,
            cx,
            nonce.as_ref(),
        )
    }
}

impl<C, L, B> WebRender<L, B> for LinkedRenderBoundary<'_, C>
where
    C: WebRender<L, B>,
    B: WriteBuf,
    L: DataLoader,
{
    #[inline]
    fn render(
        self,
        cx: &mut WebContext<L, B>,
    ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
        RenderOutcome::pending(async move {
            let Self {
                child,
                site,
                signal_state,
                query_state,
                mutation_state,
            } = self;
            if !linked_site_is_active(site)? {
                return child.render(cx).resolve().await;
            }

            let signal_state = require_active_signal_state(signal_state)?;
            let nonce = write_prefix(site, cx)?;
            child.render(cx).resolve().await?;
            write_suffix(
                site,
                signal_state,
                query_state,
                mutation_state,
                cx,
                nonce.as_ref(),
            )
        })
    }
}

#[inline]
#[doc(hidden)]
pub fn linked_site_is_active(site: &LinkedRenderSitePlan) -> Result<bool, WriteError> {
    let active = site.owner_id.is_some();
    let coherent = if active {
        site.owner_root_candidate_id.is_some()
            && site.owner_strategy.is_some()
            && site.owner_asset_id.is_some()
            && site.seed_key.is_some()
    } else {
        site.owner_root_candidate_id.is_none()
            && site.owner_strategy.is_none()
            && site.owner_asset_id.is_none()
            && site.seed_key.is_none()
    };
    if coherent {
        Ok(active)
    } else {
        Err(WriteError::InvalidAttribute(
            "incoherent RSJS linked render-site owner metadata",
        ))
    }
}

#[inline]
fn write_prefix<B: WriteBuf, L: DataLoader>(
    site: &'static LinkedRenderSitePlan,
    cx: &mut WebContext<L, B>,
) -> Result<Option<CspNonce>, WriteError> {
    let owner_asset_id = site.owner_asset_id.ok_or(WriteError::InvalidAttribute(
        "active RSJS linked site is missing its owner asset",
    ))?;
    if site.is_owner_root() {
        cx.rsjs_island_used(owner_asset_id);
    }

    let seed_key = site.seed_key.ok_or(WriteError::InvalidAttribute(
        "active RSJS linked site is missing its seed key",
    ))?;
    cx.out
        .extend_static_str("<rsjs-island data-rsjs-island-root=\"")?;
    cx.out.extend_str(seed_key)?;
    cx.out
        .extend_static_str("\" data-rsjs-linked-candidate=\"")?;
    proa_core::WebRenderSync::render(site.candidate_id, cx)?;
    cx.out.extend_static_str("\">")?;
    Ok(cx.csp_nonce_cloned())
}

#[inline]
fn write_suffix<B: WriteBuf, L: DataLoader>(
    site: &'static LinkedRenderSitePlan,
    signal_state: &str,
    query_state: Option<&str>,
    mutation_state: Option<&str>,
    cx: &mut WebContext<L, B>,
    nonce: Option<&CspNonce>,
) -> Result<(), WriteError> {
    let seed_key = site.seed_key.ok_or(WriteError::InvalidAttribute(
        "active RSJS linked site is missing its seed key",
    ))?;
    cx.out
        .extend_static_str("</rsjs-island><script type=\"application/json\" data-rsjs-island=\"")?;
    cx.out.extend_str(seed_key)?;
    cx.out.extend_static_str("\"")?;
    write_nonce(cx, nonce)?;
    cx.out.extend_static_str(">")?;
    cx.out.extend_str(signal_state)?;
    cx.out.extend_static_str("</script>")?;

    if let Some(query_state) = query_state {
        write_state_script(
            cx,
            " data-rsjs-island-queries=\"",
            site.fragment_asset_id,
            query_state,
            nonce,
        )?;
    }
    if let Some(mutation_state) = mutation_state {
        write_state_script(
            cx,
            " data-rsjs-island-mutations=\"",
            site.fragment_asset_id,
            mutation_state,
            nonce,
        )?;
    }
    Ok(())
}

#[inline]
fn require_active_signal_state(signal_state: Option<&str>) -> Result<&str, WriteError> {
    signal_state.ok_or(WriteError::InvalidAttribute(
        "active RSJS linked site is missing its signal seed",
    ))
}

#[inline]
fn write_text_binding_prefix<B: WriteBuf, L: DataLoader>(
    marker: &str,
    cx: &mut WebContext<L, B>,
) -> Result<(), WriteError> {
    cx.out.extend_static_str("<span data-rsjs-bind=\"")?;
    cx.out.extend_str(marker)?;
    cx.out.extend_static_str("\">")
}

#[inline]
fn write_nonce<B: WriteBuf, L: DataLoader>(
    cx: &mut WebContext<L, B>,
    nonce: Option<&CspNonce>,
) -> Result<(), WriteError> {
    if let Some(nonce) = nonce {
        nonce.write_html_attr(&mut cx.out)?;
    }
    Ok(())
}

#[inline]
fn write_state_script<B: WriteBuf, L: DataLoader>(
    cx: &mut WebContext<L, B>,
    attribute: &'static str,
    fragment_asset_id: &'static str,
    state: &str,
    nonce: Option<&CspNonce>,
) -> Result<(), WriteError> {
    cx.out
        .extend_static_str("<script type=\"application/json\"")?;
    cx.out.extend_static_str(attribute)?;
    cx.out.extend_str(fragment_asset_id)?;
    cx.out.extend_static_str("\"")?;
    write_nonce(cx, nonce)?;
    cx.out.extend_static_str(">")?;
    cx.out.extend_str(state)?;
    cx.out.extend_static_str("</script>")
}

#[cfg(test)]
mod tests {
    use super::*;

    static SERVER_SITE: LinkedRenderSitePlan = LinkedRenderSitePlan::new(
        [1; 32],
        0,
        None,
        None,
        None,
        None,
        None,
        "server_fragment",
        &[],
        &[],
        &[],
    );
    static ROOT_SITE: LinkedRenderSitePlan = LinkedRenderSitePlan::new(
        [2; 32],
        7,
        Some(3),
        Some(7),
        Some(crate::component_abi::LinkedOwnerActivationStrategy::Visible),
        Some("rsjs_owner_test_3"),
        Some("rsjs_owner_test_3"),
        "root_fragment",
        &[],
        &[],
        &[],
    );
    static MEMBER_SITE: LinkedRenderSitePlan = LinkedRenderSitePlan::new(
        [2; 32],
        12,
        Some(3),
        Some(7),
        Some(crate::component_abi::LinkedOwnerActivationStrategy::Visible),
        Some("rsjs_owner_test_3"),
        Some("rsjs_member_test_12"),
        "member_fragment",
        &[],
        &[],
        &[],
    );

    struct Bytes(&'static [u8]);

    impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for Bytes {
        fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
            cx.out.extend(self.0)
        }
    }

    const LINKED_PROVIDER_SCOPE_ID: [u8; 32] = [0x55; 32];
    const LINKED_PROVIDER_HOST: u64 = 9;
    const LINKED_PROVIDER_SITE: u32 = 3;

    fn linked_provider_occurrence() -> RsjsLinkedProviderOccurrenceKey {
        RsjsLinkedProviderOccurrenceKey::new(
            LINKED_PROVIDER_SCOPE_ID,
            LINKED_PROVIDER_HOST,
            LINKED_PROVIDER_SITE,
        )
    }

    struct LinkedProviderSyncProbe;

    impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for LinkedProviderSyncProbe {
        fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
            let (value, _) = cx.rsjs_shared_state_acquire_linked::<u8>(
                linked_provider_occurrence(),
                "test.linked-wrapper",
                "sha256:linked-wrapper",
                "LinkedWrapperState",
                "LinkedProviderSyncProbe",
            )?;
            cx.out.extend(&[*value])
        }
    }

    struct LinkedProviderAsyncProbe;

    impl<L: DataLoader, B: WriteBuf> WebRender<L, B> for LinkedProviderAsyncProbe {
        fn render(
            self,
            cx: &mut WebContext<L, B>,
        ) -> RenderOutcome<impl Future<Output = Result<(), WriteError>>> {
            RenderOutcome::pending(async move {
                tokio::task::yield_now().await;
                let (value, _) = cx.rsjs_shared_state_acquire_linked::<u8>(
                    linked_provider_occurrence(),
                    "test.linked-wrapper-async",
                    "sha256:linked-wrapper-async",
                    "LinkedWrapperAsyncState",
                    "LinkedProviderAsyncProbe",
                )?;
                cx.out.extend(&[*value])
            })
        }
    }

    #[test]
    fn linked_provider_children_tag_only_the_child_render_extent() {
        let mut output = Vec::new();
        let mut cx = WebContext::with_buffer(&mut output);
        let _scope = cx
            .rsjs_shared_state_enter(
                "test.linked-wrapper",
                "sha256:linked-wrapper",
                "LinkedWrapperState",
                &[],
                std::rc::Rc::new(61u8),
                "{\"value\":61}".to_owned(),
            )
            .unwrap();

        WebRenderSync::render(
            LinkedSharedStateProviderChildren::new(
                LinkedProviderSyncProbe,
                LINKED_PROVIDER_SCOPE_ID,
                LINKED_PROVIDER_HOST,
                LINKED_PROVIDER_SITE,
            ),
            &mut cx,
        )
        .unwrap();
        assert!(
            cx.rsjs_shared_state_acquire_linked::<u8>(
                linked_provider_occurrence(),
                "test.linked-wrapper",
                "sha256:linked-wrapper",
                "LinkedWrapperState",
                "AfterLinkedProviderChildren",
            )
            .is_err(),
            "the linked occurrence tag must be removed after the child finishes"
        );
        drop(cx);
        assert_eq!(output, [61]);
    }

    #[tokio::test]
    async fn linked_provider_children_keep_the_tag_across_async_suspension() {
        let mut output = Vec::new();
        let mut cx = WebContext::with_buffer(&mut output);
        let _scope = cx
            .rsjs_shared_state_enter(
                "test.linked-wrapper-async",
                "sha256:linked-wrapper-async",
                "LinkedWrapperAsyncState",
                &[],
                std::rc::Rc::new(62u8),
                "{\"value\":62}".to_owned(),
            )
            .unwrap();

        WebRender::render(
            LinkedSharedStateProviderChildren::new(
                LinkedProviderAsyncProbe,
                LINKED_PROVIDER_SCOPE_ID,
                LINKED_PROVIDER_HOST,
                LINKED_PROVIDER_SITE,
            ),
            &mut cx,
        )
        .resolve()
        .await
        .unwrap();
        drop(cx);
        assert_eq!(output, [62]);
    }

    #[test]
    fn server_site_is_byte_for_byte_and_publishes_no_asset() {
        let mut output = Vec::new();
        let mut cx = WebContext::with_buffer(&mut output);
        LinkedRenderBoundary::new(Bytes(b"<p>server</p>"), &SERVER_SITE, None, None, None)
            .render(&mut cx)
            .unwrap();
        assert!(cx.rsjs_islands_used().is_empty());
        drop(cx);
        assert_eq!(output, b"<p>server</p>");
    }

    #[test]
    fn helper_parameters_reuse_owned_strings_and_lend_borrowed_fallbacks() {
        use std::borrow::Cow;

        let original = String::from("computed");
        let ptr = original.as_ptr();
        let owned: String = HelperArgument::helper_argument(&mut Cow::Owned(original));
        assert_eq!(ptr, owned.as_ptr());

        let fallback = "idle";
        let mut value = Cow::Borrowed(fallback);
        let borrowed: &str = HelperArgument::helper_argument(&mut value);
        assert_eq!(borrowed.as_ptr(), fallback.as_ptr());
        assert!(matches!(value, Cow::Borrowed(_)));
    }

    #[test]
    fn optional_memo_attributes_use_the_normal_url_policy() {
        let safe = Some(String::from("/items?a=1&b=2"));
        let mut output = Vec::new();
        let mut cx = WebContext::with_buffer(&mut output);
        safe.borrow_attr()
            .render_url_attr(" href=\"", " href", &mut cx)
            .unwrap();
        None::<String>
            .borrow_attr()
            .render_url_attr(" href=\"", " href", &mut cx)
            .unwrap();
        drop(cx);
        assert_eq!(output, br#" href="/items?a=1&amp;b=2""#);

        let blocked = Some(String::from("javascript:alert(1)"));
        let result = std::panic::catch_unwind(|| {
            let mut output = Vec::new();
            let mut cx = WebContext::with_buffer(&mut output);
            blocked
                .borrow_attr()
                .render_url_attr(" href=\"", " href", &mut cx)
                .unwrap();
            drop(cx);
            output
        });
        if cfg!(debug_assertions) {
            assert!(result.is_err());
        } else {
            assert_eq!(result.unwrap(), br#" href="""#);
        }
    }

    #[test]
    fn linked_aria_states_only_render_for_the_owner() {
        let mut output = Vec::new();
        let mut cx = WebContext::with_buffer(&mut output);
        LinkedMarkerAttr::new(&ROOT_SITE, false)
            .render_attr(" aria-expanded=\"", " aria-expanded", &mut cx)
            .unwrap();
        LinkedMarkerAttr::new(&ROOT_SITE, true)
            .render_attr(" aria-invalid=\"", " aria-invalid", &mut cx)
            .unwrap();
        LinkedMarkerAttr::new(&SERVER_SITE, true)
            .render_attr(" aria-busy=\"", " aria-busy", &mut cx)
            .unwrap();
        drop(cx);
        assert_eq!(output, br#" aria-expanded="false" aria-invalid="true""#);
    }

    #[test]
    fn linked_url_attributes_delegate_to_the_inner_value_only_for_owners() {
        use proa_core::shared::attr_value::display_attr;
        let mut output = Vec::new();
        let mut cx = WebContext::with_buffer(&mut output);
        let text = crate::text_format::TextString("/docs?a=1&b=2".into());
        let owner = LinkedMarkerAttr::new(&ROOT_SITE, text);
        assert_eq!(owner.url_str(), Some("/docs?a=1&b=2"));
        owner.render_url_attr(" href=\"", " href", &mut cx).unwrap();
        LinkedMarkerAttr::new(&ROOT_SITE, display_attr("/images/a&b.png"))
            .render_url_attr(" src=\"", " src", &mut cx)
            .unwrap();
        LinkedMarkerAttr::new(&SERVER_SITE, display_attr("/omitted"))
            .render_url_attr(" src=\"", " src", &mut cx)
            .unwrap();
        drop(cx);
        assert_eq!(
            output,
            br#" href="/docs?a=1&amp;b=2" src="/images/a&amp;b.png""#
        );
    }

    #[test]
    fn marker_attributes_follow_the_exact_occurrence_owner() {
        let calls = core::cell::Cell::new(0_u32);
        let mut server_output = Vec::new();
        let mut server_cx = WebContext::with_buffer(&mut server_output);
        let server_attr = LinkedMarkerAttr::from_fn(&SERVER_SITE, || {
            calls.set(calls.get() + 1);
            "4"
        });
        assert!(
            !server_attr.is_boolean_attr(),
            "a disabled marker must not report boolean-attribute semantics"
        );
        server_attr
            .render_attr(
                " data-rsjs-handler=\"",
                " data-rsjs-handler",
                &mut server_cx,
            )
            .unwrap();
        server_attr.render_attr_value(&mut server_cx).unwrap();
        drop(server_cx);
        assert!(
            server_output.is_empty(),
            "a pure-SSR occurrence must not retain inert hydration lookup bytes"
        );
        assert_eq!(
            calls.get(),
            0,
            "a pure-SSR occurrence must not evaluate a marker payload factory"
        );

        let mut owner_output = Vec::new();
        let mut owner_cx = WebContext::with_buffer(&mut owner_output);
        LinkedMarkerAttr::from_fn(&ROOT_SITE, || {
            calls.set(calls.get() + 1);
            "4"
        })
        .render_attr(" data-rsjs-handler=\"", " data-rsjs-handler", &mut owner_cx)
        .unwrap();
        drop(owner_cx);
        assert_eq!(owner_output, b" data-rsjs-handler=\"4\"");
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn owner_values_do_not_run_their_factory_for_pure_ssr() {
        let calls = core::cell::Cell::new(0_u32);
        let server_value = linked_owner_value(&SERVER_SITE, || {
            calls.set(calls.get() + 1);
            Ok::<_, WriteError>(String::from("server seed"))
        })
        .unwrap();
        assert!(server_value.is_none());
        assert_eq!(calls.get(), 0);

        let owner_value = linked_owner_value(&ROOT_SITE, || {
            calls.set(calls.get() + 1);
            Ok::<_, WriteError>(String::from("owner seed"))
        })
        .unwrap();
        assert_eq!(owner_value.as_deref(), Some("owner seed"));
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn text_binding_carrier_exists_only_for_owned_occurrences() {
        let mut server_output = Vec::new();
        let mut server_cx = WebContext::with_buffer(&mut server_output);
        WebRenderSync::render(
            LinkedTextBinding::new(proa_core::text::text("<server>"), &SERVER_SITE, "4"),
            &mut server_cx,
        )
        .unwrap();
        drop(server_cx);
        assert_eq!(
            server_output, b"&lt;server&gt;",
            "the inactive path must preserve ordinary text escaping without adding a carrier"
        );

        let mut owner_output = Vec::new();
        let mut owner_cx = WebContext::with_buffer(&mut owner_output);
        WebRenderSync::render(
            LinkedTextBinding::new(proa_core::text::text("<owner>"), &ROOT_SITE, "4"),
            &mut owner_cx,
        )
        .unwrap();
        drop(owner_cx);
        assert_eq!(
            owner_output,
            b"<span data-rsjs-bind=\"4\">&lt;owner&gt;</span>"
        );
    }

    #[test]
    fn owner_root_emits_seed_records_and_publishes_one_owner_asset() {
        let mut output = Vec::new();
        let mut cx = WebContext::with_buffer(&mut output);
        LinkedRenderBoundary::new(
            Bytes(b"<button>go</button>"),
            &ROOT_SITE,
            Some("{\"signals\":[1]}"),
            Some("{\"0\":{\"data\":\"ok\"}}"),
            Some("{}"),
        )
        .render(&mut cx)
        .unwrap();
        let assets = cx.rsjs_islands_used().iter().copied().collect::<Vec<_>>();
        drop(cx);
        assert_eq!(
            String::from_utf8(output).unwrap(),
            concat!(
                "<rsjs-island data-rsjs-island-root=\"rsjs_owner_test_3\" ",
                "data-rsjs-linked-candidate=\"7\"><button>go</button></rsjs-island>",
                "<script type=\"application/json\" data-rsjs-island=\"rsjs_owner_test_3\">",
                "{\"signals\":[1]}</script>",
                "<script type=\"application/json\" data-rsjs-island-queries=\"root_fragment\">",
                "{\"0\":{\"data\":\"ok\"}}</script>",
                "<script type=\"application/json\" data-rsjs-island-mutations=\"root_fragment\">",
                "{}</script>",
            )
        );
        assert_eq!(assets, vec!["rsjs_owner_test_3"]);
    }

    #[test]
    fn active_owner_requires_a_signal_seed() {
        let mut output = Vec::new();
        let mut cx = WebContext::with_buffer(&mut output);
        let error =
            LinkedRenderBoundary::new(Bytes(b"<button>go</button>"), &ROOT_SITE, None, None, None)
                .render(&mut cx)
                .expect_err("an active owner cannot publish without a signal seed");
        assert!(matches!(
            error,
            WriteError::InvalidAttribute("active RSJS linked site is missing its signal seed")
        ));
        drop(cx);
        assert!(
            output.is_empty(),
            "missing owner seed metadata must fail before wrapper or child bytes are committed"
        );
    }

    #[test]
    fn fused_member_emits_its_own_seed_without_republishing_owner_asset() {
        let mut output = Vec::new();
        let mut cx = WebContext::with_buffer(&mut output);
        LinkedRenderBoundary::new(
            Bytes(b"<span>member</span>"),
            &MEMBER_SITE,
            Some("{\"signals\":[]}"),
            None,
            None,
        )
        .render(&mut cx)
        .unwrap();
        assert!(cx.rsjs_islands_used().is_empty());
        drop(cx);
        assert_eq!(
            String::from_utf8(output).unwrap(),
            concat!(
                "<rsjs-island data-rsjs-island-root=\"rsjs_member_test_12\" ",
                "data-rsjs-linked-candidate=\"12\"><span>member</span></rsjs-island>",
                "<script type=\"application/json\" data-rsjs-island=\"rsjs_member_test_12\">",
                "{\"signals\":[]}</script>",
            )
        );
    }
}
