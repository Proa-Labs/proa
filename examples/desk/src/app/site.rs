// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Example data, and the account the current URL names.

use axum::{
    extract::{FromRequestParts, Path},
    http::{request::Parts, StatusCode},
    Extension, RequestPartsExt as _,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[derive(Clone)]
pub struct Account {
    pub id: &'static str,
    pub name: &'static str,
    pub plan: Option<&'static str>,
}

#[derive(Clone)]
pub struct Site {
    accounts: &'static [Account],
    reads: Arc<AtomicUsize>,
}

impl Site {
    pub fn demo() -> Self {
        const fn account(
            id: &'static str,
            name: &'static str,
            plan: Option<&'static str>,
        ) -> Account {
            Account { id, name, plan }
        }
        const ACCOUNTS: &[Account] = &[
            account("acme", "Acme", Some("Pro")),
            account("a&b", "A & B", Some("Team")),
            account("trial", "Trial", None),
        ];
        Self {
            accounts: ACCOUNTS,
            reads: Arc::default(),
        }
    }

    /// Lookups so far.
    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }

    fn find(&self, org: &str) -> Option<Account> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.accounts.iter().find(|a| a.id == org).cloned()
    }
}

#[derive(serde::Deserialize)]
struct Org {
    org: String,
}

// Ask for `Cached<Account>` to share one lookup between the layout and the Page.
// A real application also checks that the viewer may see the account.
impl<S: Send + Sync> FromRequestParts<S> for Account {
    type Rejection = StatusCode;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, StatusCode> {
        let Path(Org { org }) = parts.extract().await.map_err(|_| StatusCode::BAD_REQUEST)?;
        let Extension(site) = parts
            .extract::<Extension<Site>>()
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        site.find(&org).ok_or(StatusCode::NOT_FOUND)
    }
}
