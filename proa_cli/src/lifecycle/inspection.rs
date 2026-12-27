// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Inspection is a snapshot of the last successful check or build at this
//! project root. Descriptor diagnostics explain local roots and crossings.
//! Only the validated final plan can say which occurrences own browser code.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use rsjs_ir::final_plan::{
    hex_id, inspect_component_sites, inspection_record_name, FinalOwnerActivationStrategy,
    FinalOwnerRole,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::{LinkedBuild, PreparedLinkedCargo};
use crate::rsjs::{self, ExplainedHydrationStrategy};

const SNAPSHOT_VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
struct Snapshot {
    version: u32,
    build: Build,
    components: Vec<Component>,
    missing: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Build {
    package_id: String,
    target_name: String,
    profile: String,
    target_triple: Option<String>,
    plan_id: String,
}

#[derive(Serialize, Deserialize)]
struct Component {
    key: String,
    record: Value,
    linked: Linked,
}

#[derive(Serialize, Deserialize)]
struct Linked {
    fragment_asset_id: Option<String>,
    sites: Vec<Site>,
}

#[derive(Serialize, Deserialize)]
struct Site {
    candidate_id: u32,
    standalone: bool,
    role: Role,
    owner_asset_id: Option<String>,
    owner_strategy: Option<ExplainedHydrationStrategy>,
}

// The final plan calls immediate hydration "eager". Keep the public CLI
// spelling and preserve the event or media query when comparing sites.
fn owner_strategy(strategy: FinalOwnerActivationStrategy) -> ExplainedHydrationStrategy {
    use FinalOwnerActivationStrategy::*;
    let (kind, argument) = match strategy {
        Eager => ("immediate", None),
        Visible => ("visible", None),
        Idle => ("idle", None),
        Interaction { event } => ("interaction", event),
        Media { query } => ("media", Some(query)),
    };
    ExplainedHydrationStrategy {
        kind: kind.to_owned(),
        label: match argument {
            Some(value) => format!("{kind}:{value}"),
            None => kind.to_owned(),
        },
        ignored: false,
    }
}

impl Linked {
    fn common_hydration(&self) -> Option<ExplainedHydrationStrategy> {
        let mut strategies = self
            .sites
            .iter()
            .filter_map(|site| site.owner_strategy.as_ref());
        let first = strategies.next()?;
        strategies
            .all(|other| other == first)
            .then(|| first.clone())
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Role {
    ServerOnly,
    Root,
    Member,
}

fn index_path(root: &Path, target: &Path) -> Result<PathBuf> {
    // Multiple projects can share one Cargo target. Never use a package name,
    // path supplied in a sidecar or a global newest-file search as identity.
    let root = root.canonicalize()?;
    let key = hex_id(&Sha256::digest(root.as_os_str().as_encoded_bytes()).into());
    Ok(target.join("rsjs/linked").join(key + ".json"))
}

pub(super) fn publish(prepared: &PreparedLinkedCargo, output: &LinkedBuild) {
    if let Err(error) = write_snapshot(prepared, output) {
        eprintln!("warning: could not refresh RSJS inspection data ({error:#}). An older snapshot may still be active.");
    }
}

// Cargo may legitimately reuse a descriptor after the diagnostic cache has
// been removed. Recover only that exact unit and record, never an older
// component by name. Always recompute its selection from today's link.
fn prior_records(path: &Path) -> BTreeMap<String, Value> {
    fs::read(path)
        .ok()
        .and_then(|raw| serde_json::from_slice::<Snapshot>(&raw).ok())
        // Version 1 lacks owner timing, but its diagnostic records are reusable.
        .filter(|snapshot| matches!(snapshot.version, 1 | SNAPSHOT_VERSION))
        .map(|snapshot| {
            snapshot
                .components
                .into_iter()
                .map(|item| (item.key, item.record))
                .collect()
        })
        .unwrap_or_default()
}

fn write_snapshot(prepared: &PreparedLinkedCargo, output: &LinkedBuild) -> Result<()> {
    let request = &prepared.request;
    let target = &request.descriptor.source_exclusion_directory;
    let path = index_path(&request.descriptor.working_directory, target)?;
    let plan_id = *output.semantic().plan_id.as_bytes();
    let mut snapshot = Snapshot {
        version: SNAPSHOT_VERSION,
        build: Build {
            package_id: request.root.package_id.clone(),
            target_name: request.root.target_name.clone(),
            profile: prepared.profile.clone(),
            target_triple: prepared.target_triple.clone(),
            plan_id: hex_id(&plan_id),
        },
        components: Vec::new(),
        missing: Vec::new(),
    };
    if let LinkedBuild::Full(full) = output {
        let mut selections =
            inspect_component_sites(plan_id, &fs::read(output.semantic_plan_path())?)
                .map_err(anyhow::Error::msg)?;
        let mut previous = None;
        for component in &full.transport.components {
            let unit = *component.definition.unit.as_bytes();
            let record = component.definition.record;
            let key = inspection_record_name(&unit, &record);
            let file = target.join("rsjs/inspection").join(&key);
            let descriptor = &component.payload["component_descriptor"];
            let fingerprint = &component.payload["transport"]["component_input_fingerprint"];
            let diagnostic = fs::read(file)
                .ok()
                .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
                .or_else(|| {
                    previous
                        .get_or_insert_with(|| prior_records(&path))
                        .remove(&key)
                })
                .filter(|value| {
                    value["input_fingerprint"] == *fingerprint
                        && value["analysis_id"] == descriptor["asset_id"]
                        && value["struct_name"] == descriptor["struct_name"]
                        && value["format"] == "rsjs.strategy"
                        && value["strategy_version"] == 1
                });
            let Some(diagnostic) = diagnostic else {
                snapshot.missing.push(
                    descriptor["struct_name"]
                        .as_str()
                        .unwrap_or("unknown")
                        .to_owned(),
                );
                continue;
            };
            let selection = selections
                .remove(&key)
                .context("missing final RSJS component")?;
            let sites: Vec<_> = selection
                .sites
                .into_iter()
                .map(|site| Site {
                    candidate_id: site.candidate_id,
                    standalone: Some(site.candidate_id) == selection.standalone_candidate_id,
                    role: match site.owner_role {
                        FinalOwnerRole::Root { .. } => Role::Root,
                        FinalOwnerRole::Member { .. } => Role::Member,
                        FinalOwnerRole::ServerOnly => Role::ServerOnly,
                    },
                    owner_asset_id: site.owner_asset_id,
                    owner_strategy: site.owner_strategy.map(owner_strategy),
                })
                .collect();
            let fragment_asset_id = sites
                .iter()
                .any(|site| site.role != Role::ServerOnly)
                .then_some(selection.fragment_asset_id);
            snapshot.components.push(Component {
                key,
                record: diagnostic,
                linked: Linked {
                    fragment_asset_id,
                    sites,
                },
            });
        }
    }
    // Replace even on a successful empty single pass. A failed compiler
    // invocation or a partial write must never splice two builds together.
    let dir = path.parent().expect("inspection directory");
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, &snapshot)?;
    temp.persist(&path)?;
    if !snapshot.missing.is_empty() {
        eprintln!(
            "warning: RSJS inspection data missing for {} component(s). Run proa check with a fresh writable CARGO_TARGET_DIR to regenerate it.",
            snapshot.missing.len()
        );
    }
    Ok(())
}

impl Component {
    fn matches(&self, selector: &str) -> bool {
        ["struct_name", "struct_path", "analysis_id"]
            .iter()
            .any(|field| self.record[*field] == selector)
            || self.key.strip_suffix(".json") == Some(selector)
            || self.linked.fragment_asset_id.as_deref() == Some(selector)
            || self.linked.sites.iter().any(|site| {
                site.role == Role::Root && site.owner_asset_id.as_deref() == Some(selector)
            })
    }

    fn owner(&self) -> Option<String> {
        let mut roots = self
            .linked
            .sites
            .iter()
            .filter(|site| site.role == Role::Root);
        let first = roots.next()?;
        roots
            .next()
            .is_none()
            .then(|| first.owner_asset_id.clone())
            .flatten()
    }

    fn strategy(&self) -> &'static str {
        if self.linked.fragment_asset_id.is_none() {
            "server_only"
        } else if self.linked.sites.iter().any(|site| site.role == Role::Root) {
            "ssr_hydrate"
        } else {
            "fused_member"
        }
    }
}

/// A literal path always opts into a single provisional sidecar. A linked
/// snapshot with no matches is authoritative, even when older sidecars exist.
fn lookup(root: &Path, selector: Option<&str>) -> Result<Option<(PathBuf, Snapshot)>> {
    if selector.is_some_and(|s| Path::new(s).is_file()) || !root.join("Cargo.toml").is_file() {
        return Ok(None);
    }
    let target = crate::config::cargo_target_directory(root).context(
        "cannot locate the RSJS snapshot. Check the Cargo manifest or pass a strategy sidecar path",
    )?;
    let path = index_path(root, &target)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    let mut snapshot: Snapshot = serde_json::from_slice(&fs::read(&path)?).with_context(|| {
        format!(
            "invalid RSJS inspection data in {}; run proa check",
            path.display()
        )
    })?;
    ensure!(
        snapshot.version == SNAPSHOT_VERSION,
        "unsupported RSJS inspection version; run proa check"
    );
    if let Some(selector) = selector {
        snapshot
            .components
            .retain(|component| component.matches(selector));
        match snapshot.components.len() {
            1 => (),
            0 if !snapshot.missing.is_empty() => bail!(
                "no report for `{selector}` in the last linked build of `{}`. Missing analysis for {}. Run proa check with a fresh writable CARGO_TARGET_DIR and inspect with the same directory. Verify the project uses Proa macros with linked inspection support.",
                snapshot.build.target_name, snapshot.missing.join(", ")
            ),
            0 => bail!("no component matching `{selector}` in the last linked build of `{}`; run proa check for the desired binary", snapshot.build.target_name),
            _ => {
                let candidates = snapshot.components.iter().map(|component| {
                    let id = component.record["analysis_id"].as_str().unwrap_or("unknown");
                    let source = &component.record["source"];
                    let file = source["file"].as_str().unwrap_or("unknown source");
                    let line = source["impl_start_line"].as_u64().unwrap_or(0);
                    let key = component.key.trim_end_matches(".json");
                    format!("  {key}  {id}  {file}:{line}")
                }).collect::<Vec<_>>().join("\n");
                bail!("multiple linked definitions match `{selector}`. Select a definition key from the first column.\n{candidates}")
            }
        }
    }
    Ok(Some((path, snapshot)))
}

fn report<T: Serialize>(
    value: &T,
    json: bool,
    linked: Option<&Snapshot>,
    component: Option<&Component>,
    stale: &[String],
    plain: fn(&T, bool) -> Result<()>,
) -> Result<()> {
    if json {
        let mut body = serde_json::to_value(value)?;
        body["inspection"] = match linked {
            Some(snapshot) => json!({
                "mode": "linked", "build": snapshot.build, "missing": snapshot.missing,
                "stale": stale,
                "definition_key": component.map(|item| item.key.trim_end_matches(".json")),
                "selection": component.map(|item| &item.linked),
            }),
            None => json!({"mode": "provisional"}),
        };
        println!("{}", serde_json::to_string_pretty(&body)?);
        return Ok(());
    }
    if let Some(snapshot) = linked {
        let build = &snapshot.build;
        println!(
            "Last linked build: {} / {} ({}, {})",
            build.package_id,
            build.target_name,
            build.profile,
            build.target_triple.as_deref().unwrap_or("host")
        );
        println!("Plan: {}", build.plan_id);
        if let Some(component) = component {
            println!(
                "Definition key: {}",
                component.key.trim_end_matches(".json")
            );
            for site in &component.linked.sites {
                println!(
                    "Site {}{}: {} ({}), hydration {}",
                    site.candidate_id,
                    if site.standalone { " (standalone)" } else { "" },
                    match site.role {
                        Role::ServerOnly => "server only",
                        Role::Root => "owner",
                        Role::Member => "fused member",
                    },
                    site.owner_asset_id.as_deref().unwrap_or("no browser asset"),
                    site.owner_strategy
                        .as_ref()
                        .map_or("none", |strategy| strategy.label.as_str())
                );
            }
        }
        if !snapshot.missing.is_empty() {
            eprintln!(
                "warning: missing analysis for {}. Run proa check with a fresh writable CARGO_TARGET_DIR and inspect with the same directory. Verify the project uses Proa macros with linked inspection support.",
                snapshot.missing.join(", ")
            );
        }
        if component.is_none() {
            for warning in stale {
                eprintln!("warning: {warning}");
            }
        }
        println!("Roots and crossings describe local analysis of selected definitions.");
    } else {
        eprintln!("warning: provisional Cargo sidecars can include earlier builds; run proa check for a linked snapshot");
    }
    plain(value, false)
}

pub(crate) fn explain(root: &Path, selector: &str, json: bool) -> Result<()> {
    let Some((path, snapshot)) = lookup(root, Some(selector))? else {
        let explanation = rsjs::explain_strategy(root, selector)?;
        return report(
            &explanation,
            json,
            None,
            None,
            &[],
            rsjs::print_strategy_explanation,
        );
    };
    let component = &snapshot.components[0];
    let mut explanation = rsjs::explain_strategy_record(root, &path, &component.record)?;
    let linked = &component.linked;
    let roots = linked
        .sites
        .iter()
        .filter(|site| site.role == Role::Root)
        .count();
    let members = linked
        .sites
        .iter()
        .filter(|site| site.role == Role::Member)
        .count();
    let static_sites = linked.sites.len() - roots - members;
    explanation.source.runtime_asset_id = component.owner();
    explanation.strategy_mode = "linked".to_owned();
    explanation.render_strategy = match component.strategy() {
        "server_only" => "ServerOnly",
        "fused_member" => "Fused member",
        _ => "SSR + Hydrate",
    }
    .to_owned();
    explanation.summary = format!(
        "{} has {roots} owner, {members} fused and {static_sites} server-only sites in this plan.",
        explanation.source.struct_name
    );
    explanation.emitted.wrapper = roots > 0;
    explanation.emitted.seed_script = roots + members > 0;
    explanation.emitted.manifest_registration = roots + members > 0;
    explanation.emitted.js_asset = roots > 0;
    explanation.emitted.component_fragment_asset = linked.fragment_asset_id.is_some();
    if roots + members == 0 {
        explanation.emitted.uses_queries = false;
        explanation.emitted.uses_mutations = false;
        explanation.emitted.uses_shared_state = false;
        explanation.runtime_features.clear();
        // A server-only component has no start time. Only a requested delay
        // is worth explaining as ignored, never the default "immediate".
        explanation.hydration_strategy = explanation
            .hydration_strategy
            .filter(|strategy| strategy.kind != "immediate");
        if let Some(hydration) = &mut explanation.hydration_strategy {
            hydration.ignored = true;
        }
    } else {
        // A fused component activates with its owner, even without a wrapper.
        explanation.hydration_strategy = linked.common_hydration();
    }
    if component.record["render_strategy"] != component.strategy() {
        explanation.next_actions.clear();
    }
    report(
        &explanation,
        json,
        Some(&snapshot),
        Some(component),
        explanation.staleness.as_slice(),
        rsjs::print_strategy_explanation,
    )
}

pub(crate) fn crossings(root: &Path, selector: Option<&str>, json: bool) -> Result<()> {
    let Some((path, snapshot)) = lookup(root, selector)? else {
        let crossings = rsjs::crossing_report(root, selector)?;
        if crossings.sidecar_count == 0 {
            if json {
                let mut body = serde_json::to_value(&crossings)?;
                body["inspection"] = json!({"mode": "unavailable"});
                println!("{}", serde_json::to_string_pretty(&body)?);
            } else {
                println!("RSJS analysis unavailable. Run proa check for this project.");
            }
            return Ok(());
        }
        return report(
            &crossings,
            json,
            None,
            None,
            &[],
            rsjs::print_crossing_report,
        );
    };
    let mut summaries = Vec::new();
    let mut stale = Vec::new();
    for component in &snapshot.components {
        let (mut summary, warning) =
            rsjs::summarize_strategy_record(root, &path, &component.record)?;
        stale.extend(warning);
        summary.runtime_asset_id = component.owner();
        summary.render_strategy = component.strategy().to_owned();
        summaries.push(summary);
    }
    let crossings = rsjs::crossing_report_from_summaries(root, selector, summaries);
    report(
        &crossings,
        json,
        Some(&snapshot),
        None,
        &stale,
        rsjs::print_crossing_report,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use FinalOwnerActivationStrategy::{Interaction, Media};

    #[test]
    fn shared_timing_requires_the_same_activation_condition() {
        let member = |candidate_id, event: &str| Site {
            candidate_id,
            standalone: false,
            role: Role::Member,
            owner_asset_id: Some(format!("owner-{candidate_id}")),
            owner_strategy: Some(owner_strategy(Interaction {
                event: Some(event.to_owned()),
            })),
        };
        let mut linked = Linked {
            fragment_asset_id: Some("shared".to_owned()),
            sites: vec![member(0, "click"), member(1, "click")],
        };
        assert_eq!(
            linked.common_hydration().unwrap().label,
            "interaction:click"
        );
        linked.sites[1] = member(1, "focus");
        assert_eq!(linked.common_hydration(), None);
        let media = owner_strategy(Media {
            query: "(min-width: 900px)".to_owned(),
        });
        assert_eq!(media.label, "media:(min-width: 900px)");
    }
}
