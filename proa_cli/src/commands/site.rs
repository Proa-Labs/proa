// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! `proa site`: inspect and validate a Proa site.

use std::path::PathBuf;

use anyhow::{bail, Result};
use clap::{Args, Subcommand};

use crate::scaffold;

#[derive(Debug, Args)]
pub(crate) struct SiteArgs {
    #[command(subcommand)]
    command: SiteCommand,
}

#[derive(Debug, Subcommand)]
enum SiteCommand {
    /// Validate the opinionated Proa site structure.
    Check(SiteCheckArgs),
    /// Print discovered page routes.
    Routes(SiteRoutesArgs),
    /// Print a compact application capability dashboard.
    Status(SiteCheckArgs),
    /// Explain one owned route in Proa terms.
    Inspect(SiteInspectArgs),
    /// Print site diagnostics.
    Doctor(SiteCheckArgs),
}

#[derive(Debug, Args)]
struct SiteCheckArgs {
    /// Proa project root. Defaults to the nearest root.
    #[arg(long)]
    root: Option<PathBuf>,
    /// Emit JSON diagnostics.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct SiteRoutesArgs {
    /// Proa project root. Defaults to the nearest root.
    #[arg(long)]
    root: Option<PathBuf>,
    /// Emit JSON route data.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct SiteInspectArgs {
    /// Canonical route path to inspect.
    path: String,
    /// Proa project root. Defaults to the nearest root.
    #[arg(long)]
    root: Option<PathBuf>,
    /// Emit JSON route data.
    #[arg(long)]
    json: bool,
}

pub(crate) fn run(args: SiteArgs) -> Result<()> {
    match args.command {
        SiteCommand::Check(args) | SiteCommand::Doctor(args) => {
            let report = scaffold::site_check(args.root)?;
            scaffold::print_site_check(&report, args.json)?;
            if !report.errors.is_empty() {
                bail!("Proa site check failed");
            }
            Ok(())
        }
        SiteCommand::Routes(args) => {
            let routes = scaffold::site_routes(args.root)?;
            scaffold::print_routes(&routes, args.json)
        }
        SiteCommand::Status(args) => print_status(args.root, args.json),
        SiteCommand::Inspect(args) => print_inspect(args),
    }
}

fn print_status(root: Option<PathBuf>, json: bool) -> Result<()> {
    let root = scaffold::resolve_root(root)?;
    let config = crate::config::load_project_config(&root)?;
    let lock = crate::config::load_component_lock(&root)?;
    let database_config = config.database.as_ref();
    let package = crate::util::cargo_package_name(&root).unwrap_or_else(|| "Proa site".into());
    let starter = lock
        .scaffold_capabilities()
        .find_map(|id| id.strip_prefix("starter:"))
        .unwrap_or("custom");
    let database = database_config
        .map(|db| db.driver.as_str())
        .unwrap_or("none");
    let database_integration = database_config
        .map(|db| db.integration.as_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("integrated");
    let styling = if config
        .build
        .assets()
        .iter()
        .any(|asset| asset.kind == "tailwind")
    {
        "tailwind"
    } else {
        "css"
    };
    let scaffold_markdown = lock.scaffold_markdown();
    let markdown = scaffold_markdown.unwrap_or(false);
    let components = lock.components.len();
    let value = serde_json::json!({
        "package": package,
        "starter": starter,
        "database": database,
        "databaseIntegration": database_integration,
        "markdown": markdown,
        "components": components,
        "styling": styling
    });
    if json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("{package}");
        println!("  Starter       {starter}");
        println!(
            "  Page scaffolding {}",
            match scaffold_markdown {
                Some(true) => "HTML + Markdown",
                Some(false) => "HTML",
                None => "Defined by the application",
            }
        );
        println!("  Database      {database}");
        println!(
            "  Data          {}",
            if database == "sqlite" && database_integration == "manual" {
                "manual application-state wiring pending"
            } else if database == "sqlite" {
                "AppLoader · request-local dedupe enabled"
            } else {
                "none"
            }
        );
        println!("  UI            {components} vendored components");
        println!("  Styling       {styling}");
    }
    Ok(())
}

fn print_inspect(args: SiteInspectArgs) -> Result<()> {
    let root = scaffold::resolve_root(args.root)?;
    let routes = scaffold::site_routes(Some(root.clone()))?;
    let mut matches = routes.iter().filter(|route| route.path == args.path);
    let route = matches.next().ok_or_else(|| {
        anyhow::anyhow!("route `{}` is not in the owned route registry", args.path)
    })?;
    let source = std::fs::read_to_string(root.join(&route.file)).unwrap_or_default();
    let consumers = ["DatabaseBadge", "DatabaseCard"]
        .into_iter()
        .filter(|name| source.contains(name))
        .collect::<Vec<_>>();
    let alias = route
        .representations
        .strip_prefix("html · md:")
        .or_else(|| (route.kind == "representation").then_some(route.path.as_str()));
    let markdown = alias.and_then(|_| {
        if source.contains("MdRender<") {
            Some("MdRender")
        } else if source.contains("MdRenderSync") {
            Some("MdRenderSync")
        } else {
            None
        }
    });
    let mut value = serde_json::json!({
        "method": route.method,
        "path": route.path,
        "source": route.file,
        "kind": route.kind,
        "representations": route.representations,
        "markdownTrait": markdown,
        "loaderKey": (!consumers.is_empty()).then_some("system:database-status"),
        "consumers": consumers,
        "uniqueStaticKeys": usize::from(!consumers.is_empty()),
        "clientJavaScript": "unmeasured"
    });
    if args.json {
        // Keep the existing shape for callers inspecting a single handler.
        let others: Vec<_> = matches
            .map(|other| serde_json::json!({"method": other.method, "source": other.file}))
            .collect();
        if !others.is_empty() {
            value["additionalHandlers"] = others.into();
        }
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("Route       {} {}", route.method, route.path);
        println!("Source      {}", route.file.display());
        println!("Kind        {}", route.kind);
        println!("Represent.  {}", route.representations);
        if let (Some(alias), Some(render)) = (alias, markdown) {
            println!("Markdown    {alias} · {render} · no HTML shell");
            println!("Discovery   Link rel=alternate · Vary: Accept");
        }
        if !consumers.is_empty() {
            println!("Data        system:database-status");
            println!("Consumers   {}", consumers.join(" · "));
            println!(
                "Dedupe      {} consumers · 1 unique static key",
                consumers.len()
            );
        }
        println!("Client JS   unmeasured (see proa rsjs bytes --help)");
        for other in matches {
            println!(
                "Also        {} {} · {}",
                other.method,
                other.path,
                other.file.display()
            );
        }
    }
    Ok(())
}
