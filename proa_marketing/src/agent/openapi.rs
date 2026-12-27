// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! OpenAPI for typed HTTP handlers and the public Page representations.

use crate::data::{routes, site};

use std::collections::BTreeMap;

use utoipa::{
    openapi::{
        external_docs::ExternalDocsBuilder, info::ContactBuilder, response::ResponseBuilder,
        Content, Header, OpenApi as Document, Ref, RefOr, Response, Server,
    },
    IntoResponses, OpenApi, PartialSchema, ToSchema,
};

use crate::endpoints::{agent_discovery, api, health, llms, search};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Proa public documentation API",
        version = "2.0.0",
        description = const_format::concatcp!("Public Proa Rust framework documentation. Search and retrieval are synchronous reads, safe to repeat, and require no authentication. Pagination cursors are opaque and valid for the same result set and deployment. The complete website and legacy search contract is at ", routes::SITE_OPENAPI, ".")
    ),
    paths(
        api::search_handler,
        api::list_handler,
        api::page_handler,
        agent_discovery::site_metadata
    ),
    components(schemas(api::Problem))
)]
struct DocumentationApi;

// PageRoutes supplies the handlers. Utoipa reads these signatures to document
// the same public URLs and operation IDs as the original website.
#[allow(dead_code)]
mod page_paths {
    use super::routes;

    /// Read the Proa homepage as HTML or Markdown using the Accept header.
    ///
    /// Request text/markdown for the same page's Markdown representation. Responses
    /// include Vary: Accept so caches can distinguish the representations.
    #[utoipa::path(get, path = routes::HOME, tag = "home", operation_id = "getHomePage",
    responses((status = 200, description = "Homepage in the requested representation.", content((String = "text/html"), (String = "text/markdown")))))]
    pub(super) fn home() {}

    /// Read the Proa team page as HTML or Markdown.
    #[utoipa::path(get, path = routes::TEAM, tag = "team", operation_id = "getTeamPage",
    responses((status = 200, description = "Team profiles in the requested representation. Responses vary by Accept.", content((String = "text/html"), (String = "text/markdown")))))]
    pub(super) fn team() {}

    /// Read the same team content through its explicit Markdown URL.
    #[utoipa::path(get, path = routes::TEAM_MARKDOWN, tag = "team", operation_id = "getTeamMarkdown",
    responses((status = 200, description = "Team profiles as Markdown.", body = String, content_type = "text/markdown")))]
    pub(super) fn team_markdown() {}

    /// Get the Proa brand kit in HTML or Markdown.
    #[utoipa::path(get, path = routes::BRAND, tag = "brand", operation_id = "getBrandKit",
    responses((status = 200, description = "Brand guidelines and logo downloads. Responses vary by Accept.", content((String = "text/html"), (String = "text/markdown")))))]
    pub(super) fn brand() {}

    /// Get the same brand kit at its explicit Markdown URL.
    #[utoipa::path(get, path = routes::BRAND_MARKDOWN, tag = "brand", operation_id = "getBrandKitMarkdown",
    responses((status = 200, description = "Brand guidelines and logo downloads as Markdown.", body = String, content_type = "text/markdown")))]
    pub(super) fn brand_markdown() {}
}

/// Non-JSON content representations and legacy browser search have their own
/// contract. Tool generators can consume the v1 JSON API without accidentally
/// treating an HTML page, text corpus, or legacy scalar body as an agent tool.
#[derive(OpenApi)]
#[openapi(
    info(title = "Proa website and legacy interfaces", version = "2.0.0"),
    paths(
        api::search_handler,
        api::list_handler,
        api::page_handler,
        search::handler,
        search::post_handler,
        agent_discovery::site_metadata,
        agent_discovery::index,
        llms::site_handler,
        health::healthz,
        page_paths::home,
        page_paths::brand,
        page_paths::brand_markdown,
        page_paths::team,
        page_paths::team_markdown
    ),
    components(schemas(api::Problem))
)]
struct WebsiteApi;

impl IntoResponses for api::ApiError {
    fn responses() -> BTreeMap<String, RefOr<Response>> {
        [
            ("400", "Invalid parameters. Correct the query and retry."),
            ("404", "Unknown public document or API route."),
            ("405", "Unsupported HTTP method."),
            (
                "429",
                "Shared per-instance budget exhausted. Wait for Retry-After before retrying.",
            ),
        ]
        .into_iter()
        .map(|(status, description)| {
            let response = ResponseBuilder::new()
                .description(description)
                .content(
                    "application/problem+json",
                    Content::new(Some(Ref::from_schema_name(api::Problem::name()))),
                )
                .build();
            (status.into(), response.into())
        })
        .collect()
    }
}

fn header<T: PartialSchema>(description: &str) -> Header {
    let mut header = Header::new(T::schema());
    header.description = Some(description.into());
    header
}

fn rate_limit_headers() -> [(&'static str, Header); 5] {
    [
        (
            "RateLimit",
            header::<String>("Remaining shared per-instance budget and seconds until reset."),
        ),
        (
            "RateLimit-Policy",
            header::<String>("Shared documentation budget per sixty-second window."),
        ),
        (
            "RateLimit-Limit",
            header::<u32>("Requests per sixty-second window."),
        ),
        (
            "RateLimit-Remaining",
            header::<u32>("Requests remaining in this window."),
        ),
        (
            "RateLimit-Reset",
            header::<u64>("Seconds until the budget resets."),
        ),
    ]
}

pub fn document(origin: &str) -> Document {
    configure(DocumentationApi::openapi(), origin)
}

pub fn website_document(origin: &str) -> Document {
    configure(WebsiteApi::openapi(), origin)
}

fn configure(mut document: Document, origin: &str) -> Document {
    document.servers = Some(vec![Server::new(origin)]);
    document.external_docs = Some(
        ExternalDocsBuilder::new()
            .url(format!("{origin}{}", routes::API_GUIDE))
            .description(Some("Documentation API and MCP usage guide."))
            .build(),
    );
    document.info.contact = Some(
        ContactBuilder::new()
            .name(Some(site::ORGANIZATION))
            .url(Some(format!("{origin}{}", routes::CONTACT)))
            .build(),
    );
    document.security = Some(Vec::new());

    // The same middleware wraps versioned reads and legacy browser search.
    // Describe its headers once, including on error responses.
    for (path, item) in &mut document.paths.paths {
        if !path.starts_with(routes::API_PREFIX) {
            continue;
        }
        for operation in [item.get.as_mut(), item.post.as_mut()]
            .into_iter()
            .flatten()
        {
            for (status, response) in &mut operation.responses.responses {
                if let RefOr::T(response) = response {
                    response.headers.extend(
                        rate_limit_headers().map(|(name, value)| (name.into(), value.into())),
                    );
                    if status == "429" {
                        response.headers.insert(
                            "Retry-After".into(),
                            header::<u64>("Seconds to wait before retrying.").into(),
                        );
                    }
                }
            }
        }
    }
    document
}

#[cfg(test)]
mod tests {
    #[test]
    fn deployment_urls_are_serialized_without_json_injection() {
        let origin = "https://preview.example/\"</script>&";
        let document = serde_json::to_value(super::document(origin)).unwrap();
        assert_eq!(document["servers"][0]["url"], origin);
        assert_eq!(
            document["externalDocs"]["url"],
            format!("{origin}{}", super::routes::API_GUIDE)
        );
        assert_eq!(
            document["info"]["contact"]["url"],
            format!("{origin}{}", super::routes::CONTACT)
        );
    }
}
