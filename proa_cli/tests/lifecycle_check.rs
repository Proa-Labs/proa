// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

#[derive(Debug, PartialEq, Eq)]
struct CacheReuse {
    descriptor_reused: usize,
    descriptor_total: usize,
    final_reused: usize,
    final_total: usize,
}

fn run_check(root: &Path, target: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cargo-proa"))
        .current_dir(root)
        .env("CARGO_TARGET_DIR", target)
        .args([
            "check",
            "--root",
            root.to_str().unwrap(),
            "-p",
            "proa_linked_check_fixture",
            "--bin",
            "proa_linked_check_fixture",
            "--offline",
            "--allow-warnings",
        ])
        .output()
        .unwrap()
}

fn inspect(root: &Path, target: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cargo-proa"))
        .current_dir(root)
        .env("CARGO_TARGET_DIR", target)
        .arg("rsjs")
        .args(args)
        .arg("--json")
        .output()
        .unwrap()
}

fn inspection_json(root: &Path, target: &Path, args: &[&str]) -> serde_json::Value {
    let output = inspect(root, target, args);
    assert_success(&output);
    serde_json::from_slice(&output.stdout).unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        stdout(output),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn parse_count(value: &str) -> (usize, usize) {
    let (reused, total) = value
        .split_once('/')
        .unwrap_or_else(|| panic!("invalid cache count `{value}`"));
    (reused.parse().unwrap(), total.parse().unwrap())
}

fn cache_reuse(output: &Output) -> CacheReuse {
    let output = stdout(output);
    let line = output
        .lines()
        .find_map(|line| line.strip_prefix("linked RSJS check cache: "))
        .unwrap_or_else(|| panic!("missing linked check cache counters in:\n{output}"));
    let fields = line.split_ascii_whitespace().collect::<Vec<_>>();
    assert_eq!(fields.len(), 8, "unexpected cache counter shape: {line}");
    assert_eq!(fields[0], "descriptor", "unexpected cache counter: {line}");
    assert_eq!(fields[2], "Cargo", "unexpected cache counter: {line}");
    assert_eq!(fields[3], "artifacts", "unexpected cache counter: {line}");
    assert_eq!(fields[4], "reused;", "unexpected cache counter: {line}");
    assert_eq!(fields[5], "final", "unexpected cache counter: {line}");
    assert_eq!(fields[7], "reused", "unexpected cache counter: {line}");
    let (descriptor_reused, descriptor_total) = parse_count(fields[1]);
    let (final_reused, final_total) = parse_count(fields[6]);
    CacheReuse {
        descriptor_reused,
        descriptor_total,
        final_reused,
        final_total,
    }
}

fn linked_plan(output: &Output) -> String {
    stdout(output)
        .lines()
        .find_map(|line| line.strip_prefix("linked RSJS plan "))
        .and_then(|line| line.split_once(" for package ").map(|(plan, _)| plan))
        .unwrap_or_else(|| panic!("missing linked plan in:\n{}", stdout(output)))
        .to_string()
}

/// The source scan reads only the selected package, so it cannot see an RSJS
/// macro that a dependency expands. A single pass rejected for that reason
/// must be remembered: Cargo drops the fingerprint of the unit that failed,
/// so repeating the attempt would recompile the dependency on every command.
#[test]
fn cargo_proa_check_remembers_a_single_pass_rejected_by_a_dependency() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let ui = temp.path().join("ui");
    fs::create_dir_all(app.join("src")).unwrap();
    fs::create_dir_all(ui.join("src")).unwrap();
    let proa_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    fs::write(
        ui.join("Cargo.toml"),
        format!(
            "[package]\n\
             name = \"proa_linked_check_ui\"\n\
             version = \"0.0.0\"\n\
             edition = \"2021\"\n\n\
             [dependencies]\n\
             proa_core = {{ path = {:?} }}\n\
             proa_macros = {{ path = {:?} }}\n\
             rsjs = {{ path = {:?} }}\n",
            proa_root.join("proa_core"),
            proa_root.join("proa_macros"),
            proa_root.join("rsjs"),
        ),
    )
    .unwrap();
    fs::write(
        ui.join("src/lib.rs"),
        r#"
use proa_core::{DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use rsjs::rsjs;
use rsjs::web::dom;

pub struct StatusBadge {
    pub label: &'static str,
}

#[rsjs(component, client)]
impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for StatusBadge {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let value = rsjs::signal(String::new());
        let update = rsjs::event_handler(|event: rsjs::InputEvent<dom::HtmlInputElement>| {
            let input = event.current_target();
            let next = input.value();
            value.set(next);
        });
        proa_macros::html_sync! {
            <section>
                <input on_input={update()} />
                <strong>{self.label}{value.get()}</strong>
            </section>
        }
        .render(cx)
    }
}
"#,
    )
    .unwrap();
    let manifest = app.join("Cargo.toml");
    let package = "[package]\n\
                   name = \"proa_linked_check_fixture\"\n\
                   version = \"0.0.0\"\n\
                   edition = \"2021\"\n\n\
                   [workspace]\n";
    fs::write(
        &manifest,
        format!("{package}\n[dependencies]\nproa_linked_check_ui = {{ path = \"../ui\" }}\n"),
    )
    .unwrap();
    let source = app.join("src/main.rs");
    fs::write(
        &source,
        "fn main() {\n    let _ = proa_linked_check_ui::StatusBadge { label: \"ready\" };\n}\n",
    )
    .unwrap();

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let fetched = Command::new(cargo)
        .current_dir(&app)
        .arg("fetch")
        .output()
        .unwrap();
    assert_success(&fetched);

    const FALLBACK: &str = "RSJS macros found; running the full two-pass linked build";
    let target = temp.path().join("target");
    let first = run_check(&app, &target);
    assert_success(&first);
    assert!(stdout(&first).contains(FALLBACK), "{}", stdout(&first));
    let first_cache = cache_reuse(&first);
    assert!(first_cache.descriptor_total > 0, "{first_cache:?}");
    // The full pipeline keeps what the rejected attempt compiled.
    assert!(first_cache.final_reused > 0, "{first_cache:?}");

    let unchanged = run_check(&app, &target);
    assert_success(&unchanged);
    assert!(
        !stdout(&unchanged).contains(FALLBACK),
        "the rejected single pass was attempted again:\n{}",
        stdout(&unchanged)
    );
    let unchanged_cache = cache_reuse(&unchanged);
    assert_eq!(
        unchanged_cache.descriptor_reused, unchanged_cache.descriptor_total,
        "{unchanged_cache:?}"
    );
    assert_eq!(
        unchanged_cache.final_reused, unchanged_cache.final_total,
        "{unchanged_cache:?}"
    );

    let badge = inspection_json(&app, &target, &["explain", "StatusBadge"]);
    assert_eq!(badge["inspection"]["build"]["plan_id"], linked_plan(&first));
    assert!(badge["staleness"].is_null(), "{badge}");

    // Dropping the dependency leaves nothing to link. The next full build
    // observes the empty plan, and the build after it runs in a single pass.
    fs::write(&manifest, package).unwrap();
    fs::write(&source, "fn main() {}\n").unwrap();
    let emptied = run_check(&app, &target);
    assert_success(&emptied);
    assert!(
        stdout(&emptied).contains("linked RSJS check cache: descriptor "),
        "{}",
        stdout(&emptied)
    );
    let empty = inspection_json(&app, &target, &["crossings"]);
    assert_eq!(empty["inspection"]["mode"], "linked");
    assert_eq!(empty["sidecar_count"], 0);
    assert!(!inspect(&app, &target, &["explain", "StatusBadge"])
        .status
        .success());
    let single_pass = run_check(&app, &target);
    assert_success(&single_pass);
    let single = inspection_json(&app, &target, &["crossings"]);
    assert_eq!(
        single["inspection"]["build"]["plan_id"],
        linked_plan(&single_pass)
    );
    assert_eq!(single["sidecar_count"], 0);
    assert!(
        stdout(&single_pass).contains("linked RSJS check cache: single pass; "),
        "{}",
        stdout(&single_pass)
    );
}

#[test]
fn cargo_proa_check_links_a_real_component_and_unstaged_builds_fail_closed() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir_all(temp.path().join("src")).unwrap();
    let proa_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    fs::write(
        temp.path().join("Cargo.toml"),
        format!(
            "[package]\n\
             name = \"proa_linked_check_fixture\"\n\
             version = \"0.0.0\"\n\
             edition = \"2021\"\n\n\
             [workspace]\n\n\
             [dependencies]\n\
             proa_core = {{ path = {:?} }}\n\
             proa_macros = {{ path = {:?} }}\n\
             rsjs = {{ path = {:?} }}\n",
            proa_root.join("proa_core"),
            proa_root.join("proa_macros"),
            proa_root.join("rsjs"),
        ),
    )
    .unwrap();
    let source = temp.path().join("src/main.rs");
    let initial_source = r#"
use proa_core::{DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use rsjs::rsjs;
use rsjs::web::dom;

struct StatusBadge {
    label: &'static str,
}

#[rsjs(component, client)]
impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for StatusBadge {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let value = rsjs::signal(String::new());
        let update = rsjs::event_handler(|event: rsjs::InputEvent<dom::HtmlInputElement>| {
            let input = event.current_target();
            let next = input.value();
            value.set(next);
        });
        proa_macros::html_sync! {
            <section>
                <input on_input={update()} />
                <strong>{self.label}{value.get()}</strong>
            </section>
        }
        .render(cx)
    }
}

fn main() {
    let _ = StatusBadge { label: "ready" };
}
"#;
    fs::write(&source, initial_source).unwrap();

    // This standalone fixture resolves its own dependency graph. Prepare it
    // before the offline checks instead of relying on the CLI test runner's
    // registry cache to already contain the framework's dependencies.
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let fetched = Command::new(cargo)
        .current_dir(temp.path())
        .arg("fetch")
        .output()
        .unwrap();
    assert_success(&fetched);

    let cargo_proa = env!("CARGO_BIN_EXE_cargo-proa");
    let formatted = Command::new(cargo_proa)
        .current_dir(temp.path())
        .args(["fmt", "src/main.rs"])
        .output()
        .unwrap();
    assert!(
        formatted.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&formatted.stdout),
        String::from_utf8_lossy(&formatted.stderr)
    );

    let target = temp.path().join("outer-target");
    let before = inspection_json(temp.path(), &target, &["crossings"]);
    assert_eq!(before["inspection"]["mode"], "unavailable");
    let checked = run_check(temp.path(), &target);
    assert_success(&checked);
    let first_cache = cache_reuse(&checked);
    assert!(first_cache.descriptor_total > 0, "{first_cache:?}");
    assert!(first_cache.final_total > 0, "{first_cache:?}");
    assert_eq!(first_cache.descriptor_reused, 0, "{first_cache:?}");
    assert_eq!(first_cache.final_reused, 0, "{first_cache:?}");
    let first_plan = linked_plan(&checked);
    let stdout = stdout(&checked);
    assert!(
        stdout.contains("running linked RSJS Cargo check:"),
        "{stdout}"
    );
    assert!(stdout.contains("linked RSJS plan"), "{stdout}");
    assert!(stdout.contains("proa_linked_check_fixture"), "{stdout}");
    assert!(stdout.contains("final Cargo check artifacts:"), "{stdout}");

    // A version 1 snapshot has local diagnostics, but no linked timing.
    // Refuse to guess until a check refreshes it, even on a full cache hit.
    let first = inspection_json(temp.path(), &target, &["explain", "StatusBadge"]);
    let snapshot = Path::new(first["sidecar_path"].as_str().unwrap());
    let mut old: serde_json::Value = serde_json::from_slice(&fs::read(snapshot).unwrap()).unwrap();
    old["version"] = 1.into();
    old["components"][0]["linked"]["sites"][0]
        .as_object_mut()
        .unwrap()
        .remove("owner_strategy");
    fs::write(snapshot, serde_json::to_vec(&old).unwrap()).unwrap();
    let obsolete = inspect(temp.path(), &target, &["explain", "StatusBadge"]);
    assert!(!obsolete.status.success());
    assert!(String::from_utf8_lossy(&obsolete.stderr).contains("proa check"));

    // Reuse the exact diagnostic record when temporary mirrors are gone.
    let records = target.join("rsjs/inspection");
    fs::remove_dir_all(&records).unwrap();
    let unchanged = run_check(temp.path(), &target);
    assert_success(&unchanged);
    let unchanged_cache = cache_reuse(&unchanged);
    assert_eq!(
        unchanged_cache.descriptor_reused, unchanged_cache.descriptor_total,
        "{unchanged_cache:?}"
    );
    assert_eq!(
        unchanged_cache.final_reused, unchanged_cache.final_total,
        "{unchanged_cache:?}"
    );
    assert_eq!(linked_plan(&unchanged), first_plan);

    let plans = target
        .join(proa_cli::rsjs::build::TOOL_NAMESPACE_DIR)
        .join(if cfg!(windows) { "p" } else { "plans" });
    let plan_paths = fs::read_dir(&plans)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".semantic-plan.json"))
        })
        .collect::<Vec<_>>();
    assert_eq!(plan_paths.len(), 1, "{plan_paths:?}");
    let plan: serde_json::Value =
        serde_json::from_slice(&fs::read(&plan_paths[0]).unwrap()).unwrap();
    assert_eq!(
        plan["format"],
        serde_json::Value::String("proa.rsjs.semantic_link_plan".to_string())
    );
    assert_eq!(plan["components"].as_array().unwrap().len(), 1);

    let explain = |name: &str| inspection_json(temp.path(), &target, &["explain", name]);
    let index = || inspection_json(temp.path(), &target, &["crossings"]);
    let badge = explain("StatusBadge");
    assert_eq!(badge["hydration_strategy"]["kind"], "immediate");
    assert_eq!(
        badge["inspection"]["selection"],
        first["inspection"]["selection"]
    );
    assert_eq!(badge["inspection"]["mode"], "linked");
    assert_eq!(badge["inspection"]["build"]["plan_id"], first_plan);
    assert_eq!(badge["inspection"]["selection"]["sites"][0]["role"], "root");
    let asset_id = badge["source"]["runtime_asset_id"].as_str().unwrap();
    assert!(asset_id.starts_with("rsjs_owner_"));
    assert_eq!(explain(asset_id), badge);
    let definition = badge["inspection"]["definition_key"].as_str().unwrap();
    assert_eq!(definition.len(), 64);
    assert_eq!(explain(definition), badge);
    let selected = inspection_json(temp.path(), &target, &["crossings", definition]);
    assert_eq!(selected["sidecar_count"], 1);
    assert!(badge["staleness"].is_null(), "{badge}");
    assert_eq!(index()["sidecar_count"], 1);

    // Leave a valid, but obsolete, plain-Cargo record beside the linked snapshot.
    let strategy_dir = target.join("rsjs/strategy");
    fs::create_dir_all(&strategy_dir).unwrap();
    let legacy = strategy_dir.join("old.json");
    fs::write(&legacy, r#"{"format":"rsjs.strategy","strategy_version":1,"strategy_mode":"manifest","analysis_id":"old","struct_name":"StatusBadge","struct_path":"StatusBadge","render_strategy":"server_only"}"#).unwrap();
    assert_eq!(
        explain(legacy.to_str().unwrap())["inspection"]["mode"],
        "provisional"
    );
    let changed_source = initial_source
        .replace("StatusBadge", "UpdatedBadge")
        .replace("strong", "em")
        .replace("label: \"ready\"", "label: \"changed\"");
    // The same name with a different definition must never reuse that record.
    // A diagnostic write failure cannot turn a valid application into a failed build.
    fs::write(&records, "not a directory").unwrap();
    fs::write(&source, initial_source.replace("strong", "small")).unwrap();
    let incomplete = run_check(temp.path(), &target);
    assert_success(&incomplete);
    assert!(String::from_utf8_lossy(&incomplete.stderr).contains("CARGO_TARGET_DIR"));
    assert_eq!(
        index()["inspection"]["missing"],
        serde_json::json!(["StatusBadge"])
    );
    let missing = inspect(temp.path(), &target, &["explain", "StatusBadge"]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("CARGO_TARGET_DIR"));
    fs::remove_file(&records).unwrap();
    fs::write(&source, initial_source).unwrap();
    assert_success(&run_check(temp.path(), &target));
    fs::write(&source, &changed_source).unwrap();
    assert!(explain("StatusBadge")["staleness"].is_string());
    assert_eq!(index()["inspection"]["stale"].as_array().unwrap().len(), 1);
    let source_changed = run_check(temp.path(), &target);
    assert_success(&source_changed);
    let changed_cache = cache_reuse(&source_changed);
    assert!(
        changed_cache.descriptor_reused < changed_cache.descriptor_total,
        "{changed_cache:?}"
    );
    assert!(
        changed_cache.final_reused < changed_cache.final_total,
        "{changed_cache:?}"
    );
    assert_ne!(linked_plan(&source_changed), first_plan);
    assert!(!inspect(temp.path(), &target, &["explain", "StatusBadge"])
        .status
        .success());
    let updated = explain("UpdatedBadge");
    assert_eq!(
        updated["inspection"]["build"]["plan_id"],
        linked_plan(&source_changed)
    );
    assert_eq!(index()["sidecar_count"], 1);
    assert_eq!(index()["inspection"]["stale"], serde_json::json!([]));

    fs::write(&source, "fn main(").unwrap();
    assert!(!run_check(temp.path(), &target).status.success());
    let failed = explain("UpdatedBadge");
    assert_eq!(
        failed["inspection"]["build"],
        updated["inspection"]["build"]
    );
    assert!(failed["staleness"].is_string());

    let manifest = temp.path().join("Cargo.toml");
    let original = fs::read(&manifest).unwrap();
    fs::write(&manifest, "[broken").unwrap();
    let broken = inspect(temp.path(), &target, &["explain", "UpdatedBadge"]);
    assert!(!broken.status.success());
    assert!(String::from_utf8_lossy(&broken.stderr).contains("Cargo manifest"));
    fs::write(&manifest, original).unwrap();

    let other = initial_source.replace("strong", "span");
    let both = format!("{initial_source}\n#[allow(dead_code)] mod second {{\n{other}\n}}");
    fs::write(&source, both).unwrap();
    assert_success(&run_check(temp.path(), &target));
    let ambiguous = inspect(temp.path(), &target, &["explain", "StatusBadge"]);
    assert!(!ambiguous.status.success());
    let error = String::from_utf8_lossy(&ambiguous.stderr);
    let keys = error
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|key| key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect::<Vec<_>>();
    assert_eq!(keys.len(), 2, "{error}");
    assert_ne!(
        explain(keys[0])["source"]["analysis_id"],
        explain(keys[1])["source"]["analysis_id"]
    );
    check_linked_hydration(temp.path(), &target, &plans);
    fs::write(&source, &changed_source).unwrap();

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let plain_check_target = temp.path().join("plain-check-target");
    let plain_check = Command::new(&cargo)
        .current_dir(temp.path())
        .args([
            "check",
            "--offline",
            "--target-dir",
            plain_check_target.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        plain_check.status.success(),
        "plain Cargo check must retain local/provisional type checking:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&plain_check.stdout),
        String::from_utf8_lossy(&plain_check.stderr)
    );

    let plain_build = Command::new(&cargo)
        .current_dir(temp.path())
        .args([
            "build",
            "--offline",
            "--target-dir",
            plain_check_target.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        !plain_build.status.success(),
        "plain Cargo build must not silently link a provisional RSJS binary"
    );
    let stderr = String::from_utf8_lossy(&plain_build.stderr);
    assert!(
        stderr.contains("RSJS_ERROR_plain_cargo_build_is_not_deployable_use_cargo_proa_build"),
        "{stderr}"
    );

    let plain_target = temp.path().join("plain-final-target");
    let plain_final = Command::new(cargo)
        .current_dir(temp.path())
        .env("RSJS_FINAL_PHASE", "1")
        .env("RSJS_FINAL_CARGO_UNIT_STATUS", "mapped-v1")
        .env("RSJS_CARGO_UNIT_ID", "11".repeat(32))
        .args([
            "build",
            "--offline",
            "--target-dir",
            plain_target.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        !plain_final.status.success(),
        "plain final-mode Cargo must not produce a deployable artifact without an exact plan"
    );
    let stderr = String::from_utf8_lossy(&plain_final.stderr);
    assert!(stderr.contains("RSJS_PLAN_ID"), "{stderr}");
    assert!(stderr.contains("cargo proa build"), "{stderr}");

    // Keep the linker's source locations covered separately from the
    // synchronous-operation error the debounce macro diagnoses below.
    let unknown_type = initial_source
        .replace(
            "let value =",
            r#"let items = rsjs::signal(vec!["item".to_string()]);
        let value ="#,
        )
        .replace(
            "<section>",
            r#"<section>
                <ul>
                    {for item in items.get() {
                        proa_macros::html_sync! {
                            <li key={item}>{item}</li>
                        }
                    }}
                </ul>"#,
        );
    let (line, binding) = unknown_type
        .lines()
        .enumerate()
        .find(|(_, text)| text.contains("let items ="))
        .unwrap();
    let column = binding.find("rsjs::signal").unwrap() + 1;
    fs::write(&source, &unknown_type).unwrap();
    let failed_link = run_check(temp.path(), &target);
    assert!(!failed_link.status.success());
    let message = String::from_utf8_lossy(&failed_link.stderr).replace('\\', "/");
    assert!(
        message.contains(&format!("--> src/main.rs:{}:{column}", line + 1))
            && message.contains(&format!("{} | {binding}", line + 1))
            && message.contains(&format!("| {}^", " ".repeat(column - 1)))
            && message.contains("error[rsjs/unsupported-shape]:")
            && message.contains("= help:")
            && message.contains("signal `items`")
            && message.contains("no client type")
            && !message.contains("CargoUnitId(["),
        "{message}"
    );

    // A field seed may stay untyped until a client helper needs its value.
    // Report the signal binding before the final emitter sees an unknown type.
    let helper_input = r#"
use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::rsjs;

#[rsjs::client]
fn lower_label(value: String) -> String { value.to_lowercase() }

#[rsjs::client]
fn identity_f64(value: f64) -> f64 { value }

struct Price { amount: f64 }

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Price {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let filter = rsjs::signal("all".to_string());
        let url: rsjs::Signal<String> = rsjs::signal(cx.url("/api/issues").to_string());
        let label = rsjs::memo(|| lower_label(filter.get()));
        let amount = rsjs::signal(self.amount);
        let price = rsjs::memo(|| identity_f64(amount.get()));
        proa_macros::html_sync! {
            <p>{label.get()}{url.get()}{price.get()}</p>
        }
        .render(cx)
    }
}

fn main() {
    let _ = Price { amount: 7.0 };
}
"#;
    let (line, binding) = helper_input
        .lines()
        .enumerate()
        .find(|(_, text)| text.contains("let amount ="))
        .unwrap();
    let column = binding.find("rsjs::signal").unwrap() + 1;
    fs::write(&source, helper_input).unwrap();
    // Check the actual memo and owned signal seeds with warnings denied,
    // independently of the allow-warnings flag in the linked test harness.
    assert_success(
        &Command::new(env!("CARGO_BIN_EXE_cargo-proa"))
            .current_dir(temp.path())
            .args(["check", "--source-only"])
            .output()
            .unwrap(),
    );
    let failed = run_check(temp.path(), &target);
    let message = String::from_utf8_lossy(&failed.stderr).replace('\\', "/");
    assert!(
        !failed.status.success()
            && message.contains(&format!("--> src/main.rs:{}:{column}", line + 1))
            && message.contains(&format!("{} | {binding}", line + 1))
            && message.contains(&format!("| {}^", " ".repeat(column - 1)))
            && message.contains("error[rsjs/unsupported-shape]:")
            && message.contains("= help:")
            && message.contains("signal `amount`")
            && message.contains("let amount: rsjs::Signal<T>")
            && !message.contains("HelperArgument")
            && !message.contains("final-helper-emission"),
        "{message}"
    );
    fs::write(
        &source,
        helper_input.replace("let amount =", "let amount: rsjs::Signal<f64> ="),
    )
    .unwrap();
    assert_success(&run_check(temp.path(), &target));

    // A loop-local server value has no signal binding to annotate. The linked
    // diagnostic should identify the argument, even when it isn't the first.
    let loop_input = r#"use proa_core::{DataLoader, WebContext, WebRenderSync, WriteError};
use rsjs::rsjs;

#[rsjs::client]
fn matches_query(query: String, title: &str) -> bool {
    title.contains(query.trim())
}

struct Filter { titles: Vec<String> }

#[rsjs(component, client)]
impl<L: DataLoader> WebRenderSync<L> for Filter {
    fn render(self, cx: &mut WebContext<L>) -> Result<(), WriteError> {
        let query = rsjs::signal(String::new());
        let count = self.titles.len();
        proa_macros::html_sync! {
            <ul hidden={matches_query(query.get(), "none")}>
                {for idx in 0..count {
                    let title = self.titles[idx].as_str();
                    proa_macros::html_sync! {
                        <li hidden={!matches_query(query.get(), title)}>{title}</li>
                    }
                }}
            </ul>
        }
        .render(cx)
    }
}

fn main() { let _ = Filter { titles: vec![] }; }
"#;
    let (line, expression) = loop_input
        .lines()
        .enumerate()
        .find(|(_, text)| text.contains("!matches_query("))
        .unwrap();
    let column = expression.find("title)").unwrap() + 1;
    fs::write(&source, loop_input).unwrap();
    let failed = run_check(temp.path(), &target);
    let message = String::from_utf8_lossy(&failed.stderr).replace('\\', "/");
    assert!(
        !failed.status.success()
            && message.contains(&format!("src/main.rs:{}:{column}", line + 1))
            && message
                .contains("rsjs/helper-argument-type: argument 2 of `matches_query` expects text")
            && message.contains("write the helper logic inline")
            && !message.contains("HelperArgument")
            && !message.contains("HelperCallEdgeId")
            && !message.contains("final-helper-emission"),
        "{message}"
    );
    fs::write(
        &source,
        loop_input.replace(
            "!matches_query(query.get(), title)",
            "!title.contains(query.get().trim())",
        ),
    )
    .unwrap();
    assert_success(&run_check(temp.path(), &target));

    let supported = initial_source.replace(
        "on_input={update()}",
        "on_input={rsjs::debounce(|event| value.set(event.value()), 300)}",
    );
    fs::write(&source, &supported).unwrap();
    assert_success(&run_check(temp.path(), &target));

    // A real proc macro under the linked rustc wrapper must point back into the authored file.
    let unsupported = supported.replace("value.set(event.value())", "event.prevent_default()");
    let (line, expression) = unsupported
        .lines()
        .enumerate()
        .find(|(_, text)| text.contains("rsjs::debounce"))
        .unwrap();
    let column = expression.find("rsjs::debounce").unwrap() + 1;
    fs::write(&source, &unsupported).unwrap();
    let check = run_check(temp.path(), &target);
    assert!(!check.status.success());
    let stderr = String::from_utf8_lossy(&check.stderr).replace('\\', "/");
    assert!(
        stderr.lines().any(|text| {
            text.split_once(&format!("src/main.rs:{}:{column}", line + 1))
                .is_some_and(|(_, rest)| !rest.starts_with(|c: char| c.is_ascii_digit()))
        }),
        "{stderr}"
    );
    assert!(
        stderr.contains("rsjs::debounce")
            && stderr.contains("synchronous handler")
            && !stderr.contains("CargoUnitId(["),
        "{stderr}"
    );
}

// A live value couples the two components. Only the child specifies a delay,
// but both must wait for the browser owner selected by the final plan.
fn check_linked_hydration(root: &Path, target: &Path, plans: &Path) {
    fs::write(
        root.join("src/main.rs"),
        r#"
use proa_core::{DataLoader, WebContext, WebRenderSync, WriteBuf, WriteError};
use rsjs::rsjs;

struct Count {
    value: u32,
}

#[rsjs(component, client, strategy = "visible")]
impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for Count {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        proa_macros::html_sync! {
            <output>{self.value}</output>
        }
        .render(cx)
    }
}

struct Cart;

struct Title {}

#[rsjs(component)]
impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for Title {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        proa_macros::html_sync! {
            <h2>"Cart"</h2>
        }
        .render(cx)
    }
}

#[rsjs(component, client)]
impl<L: DataLoader, B: WriteBuf> WebRenderSync<L, B> for Cart {
    fn render(self, cx: &mut WebContext<L, B>) -> Result<(), WriteError> {
        let count = rsjs::signal(1_u32);
        proa_macros::html_sync! {
            <section>
                {Title {}}
                <button on_click={|_| count.set(count.get() + 1_u32)}>"Add"</button>
                {Count { value: count.get() }}
            </section>
        }
        .render(cx)
    }
}

fn main() {
    let _ = Cart;
}
"#,
    )
    .unwrap();
    let checked = run_check(root, target);
    assert_success(&checked);
    let title = inspection_json(root, target, &["explain", "Title"]);
    assert_eq!(title["render_strategy"], "ServerOnly");
    assert!(title["hydration_strategy"].is_null());
    let plan_path = plans.join(format!("{}.semantic-plan.json", linked_plan(&checked)));
    let plan: serde_json::Value = serde_json::from_slice(&fs::read(plan_path).unwrap()).unwrap();
    let owner = &plan["owners"][0];
    assert_eq!(owner["strategy"]["kind"], "visible");
    let candidates = owner["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 2);
    for (name, role) in [("Cart", "root"), ("Count", "member")] {
        let report = inspection_json(root, target, &["explain", name]);
        let timing = &report["hydration_strategy"];
        assert_eq!(timing["kind"], owner["strategy"]["kind"]);
        assert_eq!(timing["label"], "visible");
        assert_eq!(timing["ignored"], false);
        let sites = report["inspection"]["selection"]["sites"]
            .as_array()
            .unwrap();
        let active = sites.iter().find(|site| site["role"] == role).unwrap();
        assert_eq!(&active["owner_strategy"], timing);
        assert!(candidates.contains(&active["candidate_id"]));
        for site in sites.iter().filter(|site| site["role"] == "server_only") {
            assert_eq!(site.get("owner_strategy"), Some(&serde_json::Value::Null));
        }
    }
}
