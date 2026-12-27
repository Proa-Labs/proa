// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Example data, and the account the current URL names.

use axum::{
    extract::{FromRequestParts, Path},
    http::{request::Parts, StatusCode},
    RequestPartsExt as _,
};
use proa::{axum::PageState, NoLoader};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[derive(Clone)]
pub struct Account {
    pub id: &'static str,
    pub name: &'static str,
    pub plan: &'static str,
}

/// The router's state. A real application has a database pool here.
#[derive(Clone)]
pub struct Site {
    accounts: &'static [Account],
    reads: Arc<AtomicUsize>,
}

impl Site {
    pub fn demo() -> Self {
        const fn account(id: &'static str, name: &'static str, plan: &'static str) -> Account {
            Account { id, name, plan }
        }
        const ACCOUNTS: &[Account] = &[
            account("acme", "Acme", "Pro"),
            account("a&b", "A & B", "Team"),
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

impl PageState for Site {
    type Loader = NoLoader;
    fn loader(&self, _: &Parts) -> Arc<NoLoader> {
        Arc::default()
    }
}

#[derive(serde::Deserialize)]
struct Org {
    org: String,
}

// `Workspace::new` and `Billing::new` take this extractor. A rejection here is the
// response for both. A real application also checks that the viewer may see it.
impl FromRequestParts<Site> for Account {
    // A document visit should show the rejection. Some browsers replace an
    // empty 404 with a generic network error.
    type Rejection = (StatusCode, &'static str);

    async fn from_request_parts(parts: &mut Parts, site: &Site) -> Result<Self, Self::Rejection> {
        // The layout and the Page both ask: look the account up once per request.
        if let Some(account) = parts.extensions.get::<Self>() {
            return Ok(account.clone());
        }
        let Path(Org { org }) = parts
            .extract()
            .await
            .map_err(|_| (StatusCode::BAD_REQUEST, "Invalid workspace path"))?;
        let account = site
            .find(&org)
            .ok_or((StatusCode::NOT_FOUND, "Workspace not found"))?;
        parts.extensions.insert(account.clone());
        Ok(account)
    }
}
