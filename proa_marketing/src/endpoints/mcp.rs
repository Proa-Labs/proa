// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Stateless documentation MCP backed by the same registry as the REST API.

use std::sync::{Arc, OnceLock};

use rmcp::handler::server::common::schema_for_input;
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use rmcp::{model::*, service::RequestContext, ErrorData as McpError, RoleServer, ServerHandler};
use serde_json::Value;

use super::api;
use crate::data::{routes, site};
use crate::utils::site_url::public_site_url;

/// Reverse-DNS namespace for proa.so, followed by the server identifier.
/// This is an MCP identity, not a hostname or endpoint URL.
/// See https://github.com/modelcontextprotocol/ext-server-card/blob/main/docs/discovery.md
pub const SERVER_NAME: &str = "so.proa/docs";
pub const SERVER_VERSION: &str = "1.0.0";
pub const SERVER_TITLE: &str = const_format::concatcp!(site::NAME, " documentation");
pub const SERVER_DESCRIPTION: &str = "Search and read official Proa Rust framework documentation.";

#[derive(Clone)]
pub struct DocumentationServer;

fn tools() -> &'static [Tool] {
    static TOOLS: OnceLock<Vec<Tool>> = OnceLock::new();
    TOOLS.get_or_init(|| {
        let annotations = ToolAnnotations::new().read_only(true).destructive(false).idempotent(true).open_world(false);
        vec![
            Tool::new("search_docs", "Search official Proa Rust framework documentation by a case-insensitive phrase. Use this to find current APIs, render patterns, RSJS guidance, and deployment instructions. Returns titles, routes, Markdown URLs, and a pagination cursor; call get_doc with a returned path for the complete page.",
                schema_for_input::<api::SearchInput>().expect("search input is an object"))
                .with_raw_output_schema(output_schema::<api::DocumentList>())
                .with_annotations(annotations.clone()),
            Tool::new("get_doc", "Read a complete official Proa documentation page as Markdown with its title, description, and canonical route. Supply a path returned by search_docs or resources/list. Only published documentation is accessible; arbitrary URLs and filesystem paths are not fetched.",
                schema_for_input::<api::PageInput>().expect("document input is an object"))
                .with_raw_output_schema(output_schema::<api::Document>())
                .with_annotations(annotations),
        ]
    })
}

// Outputs describe serialization: an Option without skip_serializing_if is
// present even when null. RMCP's default helper describes deserialization.
fn output_schema<T: schemars::JsonSchema>() -> Arc<JsonObject> {
    use schemars::generate::{Contract, SchemaSettings};
    let schema = SchemaSettings::draft2020_12()
        .with(|settings| settings.contract = Contract::Serialize)
        .into_generator()
        .into_root_schema_for::<T>();
    Arc::new(
        schema
            .as_object()
            .expect("documentation output is an object")
            .clone(),
    )
}

pub(crate) fn server_info(origin: &str) -> Implementation {
    Implementation::new(SERVER_NAME, SERVER_VERSION)
        .with_title(SERVER_TITLE)
        .with_description(SERVER_DESCRIPTION)
        .with_website_url(format!("{origin}{}", routes::API_GUIDE))
}

impl ServerHandler for DocumentationServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_server_info(server_info(public_site_url()))
            .with_instructions("Public Proa Rust framework documentation. Search for a focused phrase, then read the returned page. All tools and resources are read-only and require no credentials. Cite the returned canonical documentation paths. Pagination cursors apply to this deployment; restart after an update.")
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult {
            tools: tools().to_vec(),
            ..Default::default()
        })
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        tools().iter().find(|tool| tool.name == name).cloned()
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let args = Value::Object(request.arguments.unwrap_or_default());
        let result = match request.name.as_ref() {
            "search_docs" => serde_json::from_value(args)
                .map_err(|_| {
                    api::ApiError::invalid(
                        "Expected q (string), optional limit (integer), and cursor (string).",
                    )
                })
                .and_then(api::search)
                .map(|result| serde_json::to_value(result).unwrap()),
            "get_doc" => serde_json::from_value(args)
                .map_err(|_| {
                    api::ApiError::invalid(
                        "Expected a path string from search_docs or resources/list.",
                    )
                })
                .and_then(api::get)
                .map(|result| serde_json::to_value(result).unwrap()),
            _ => {
                return Err(McpError::invalid_params(
                    "Unknown tool. Use tools/list to discover available tools.",
                    None,
                ))
            }
        };
        Ok(match result {
            Ok(result) => CallToolResult::structured(result),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(format!(
                "{}: {}",
                error.code, error.detail
            ))]),
        }
        .into())
    }

    async fn list_resources(
        &self,
        params: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let page = api::list(api::Pagination {
            limit: Some(50),
            cursor: params.and_then(|p| p.cursor),
        })
        .map_err(|error| McpError::invalid_params(error.detail, None))?;
        let resources = page
            .results
            .into_iter()
            .map(|doc| {
                let page = api::page(doc.path).expect("listed public document");
                Resource::new(
                    format!("{}{}", public_site_url(), doc.markdown_url),
                    doc.path,
                )
                .with_title(doc.title)
                .with_description(doc.description)
                .with_mime_type("text/markdown")
                .with_size(page.markdown.len() as u64)
            })
            .collect();
        Ok(ListResourcesResult {
            resources,
            next_cursor: page.next_cursor,
            ..Default::default()
        })
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        let path = request
            .uri
            .strip_prefix(public_site_url())
            .filter(|path| path.starts_with('/'))
            .ok_or_else(|| {
                McpError::invalid_params(
                    "Use a documentation URI returned by resources/list.",
                    None,
                )
            })?;
        let page = api::page(path).map_err(|error| McpError::invalid_params(error.detail, None))?;
        Ok(ReadResourceResult::new(vec![
            ResourceContents::text(page.markdown, request.uri).with_mime_type("text/markdown")
        ])
        .into())
    }
}

pub fn service() -> StreamableHttpService<DocumentationServer, LocalSessionManager> {
    let origin = public_site_url();
    let authority = origin
        .split_once("://")
        .map(|(_, authority)| authority)
        .unwrap_or(origin);
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(16 * 1024)
        .with_allowed_hosts([authority, "localhost", "127.0.0.1", "[::1]"])
        .with_allowed_origins([origin]);
    StreamableHttpService::new(
        || Ok(DocumentationServer),
        Arc::new(LocalSessionManager::default()),
        config,
    )
}
