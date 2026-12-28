// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::borrow::Cow;
use std::fmt::{self, Display};

use proa_core::{DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};

/// A bare `{}` inside a computed `text!` string. Keep the value unescaped
/// until it enters a text node or attribute. The normal streaming path for
/// a direct `text!` binding doesn't need this adapter.
#[doc(hidden)]
pub struct BareText<'a, T: ?Sized>(pub &'a T);

impl<'a, T: ?Sized> Display for BareText<'_, &'a T>
where
    BareText<'a, T>: Display,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        BareText(*self.0).fmt(f)
    }
}

impl<'a, T> Display for BareText<'a, Option<T>>
where
    BareText<'a, T>: Display,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(value) => BareText(value).fmt(f),
            None => Ok(()),
        }
    }
}

macro_rules! bare_display {
    ($($ty:ty),*) => {$(
        impl Display for BareText<'_, $ty> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                Display::fmt(self.0, f)
            }
        }
    )*};
}
bare_display!(str, String, Cow<'_, str>, TextString<'_>, bool, char);
bare_display!(i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);

impl Display for BareText<'_, ()> {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ok(())
    }
}

// Match Proa's bare float spelling (7.0, 1e40) even when the helper's
// return type is only known to rustc. Explicit format specs use std::fmt.
fn bare_float(value: impl zmij::Float, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let mut buffer = zmij::Buffer::new();
    let text = buffer.format(value);
    if let Some((head, tail)) = text.split_once('+') {
        f.write_str(head)?;
        f.write_str(tail)
    } else {
        f.write_str(text)
    }
}

impl Display for BareText<'_, f32> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        bare_float(*self.0, f)
    }
}

impl Display for BareText<'_, f64> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        bare_float(*self.0, f)
    }
}

/// Compiler-owned string argument for `text!` conditional branches.
/// Borrowed signal text stays borrowed; authored string transforms stay owned.
pub struct TextString<'a>(pub Cow<'a, str>);

impl std::fmt::Display for TextString<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self.0.as_ref(), f)
    }
}

impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for TextString<'_> {
    #[inline(always)]
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        WebRenderSync::render(self.0.as_ref(), cx)
    }
}

impl proa_core::shared::attr_value::AttrValue for TextString<'_> {
    fn should_render(&self) -> bool {
        true
    }

    fn is_boolean_attr(&self) -> bool {
        false
    }

    fn url_str(&self) -> Option<&str> {
        Some(self.0.as_ref())
    }

    fn render_attr_value<B: WriteBuf, L: DataLoader>(
        &self,
        cx: &mut WebContext<L, B>,
    ) -> Result<(), WriteError> {
        proa_core::shared::attr_value::AttrValue::render_attr_value(&self.0.as_ref(), cx)
    }
}
