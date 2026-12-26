// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::process::{Command, Output};

use serde_json::{json, Value};

fn inspect(entries: Value, args: &[&str]) -> Output {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("capture.har");
    fs::write(&file, json!({"log":{"entries":entries}}).to_string()).unwrap();
    Command::new(env!("CARGO_BIN_EXE_proa"))
        .current_dir(temp.path())
        .args(["rsjs", "bytes"])
        .arg(file)
        .args(args)
        .output()
        .unwrap()
}

fn report(entries: Value, args: &[&str]) -> Value {
    let output = inspect(entries, &[args, &["--json"]].concat());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn document(page: &str, path: &str) -> Value {
    json!({"pageref":page, "request":{"method":"GET","url":format!("https://user:secret@shop.test{path}?secret#private")},
        "response":{"status":200,"content":{"mimeType":"text/html; charset=utf-8"}}})
}

fn module(page: &str, path: &str, body: i64, size: i64) -> Value {
    json!({"pageref":page,"request":{"method":"GET","url":format!("https://cdn.test/app/{path}?token=secret#private"),
        "headers":[{"name":"Authorization","value":"secret"}]},
        "response":{"status":200,"bodySize":body,"content":{"mimeType":"text/javascript","size":size,"text":"secret"}}})
}

#[test]
fn attributes_canonical_and_hashed_modules_to_their_own_page() {
    let entries = json!([
        document("secret", "/shop"),
        module(
            "secret",
            "_proa/immutable/rsjs/runtime.fedcba0123456789.js",
            23,
            101
        ),
        module(
            "secret",
            "_proa/immutable/rsjs/island/component_row.abc1234567890123.js",
            8,
            32
        ),
        module(
            "secret",
            "_proa/immutable/rsjs/query.fedcba0123456789.js",
            17,
            76
        ),
        module("secret", "query.fedcba0123456789.js", 5, 6),
        module("second", "rsjs-runtime.js", 0, 101),
        module("second", "rsjs-runtime-query.js", 0, 76),
        module("second", "rsjs/island/item.js", 2, 3),
        module("second", "rsjs/island/item.js", 1, 3),
        document("second", "/shop"),
        document("third", "/empty"),
    ]);
    let pages = report(entries.clone(), &[]);
    assert_eq!(pages.as_array().unwrap().len(), 3);
    assert_eq!(pages[0]["route"], "/shop");
    assert!(pages[0]["transfer_bytes"].is_null());
    assert_eq!(pages[0]["body_bytes"], 48);
    assert_eq!(pages[0]["decoded_bytes"], 209);
    assert_eq!(pages[0]["modules"][0]["kind"], "core");
    assert_eq!(pages[0]["modules"][1]["kind"], "module");
    assert_eq!(pages[0]["modules"][2]["kind"], "query");
    assert_eq!(pages[1]["body_bytes"], 3);
    assert_eq!(pages[1]["decoded_bytes"], 183);
    assert_eq!(pages[2]["modules"], json!([]));
    let serialized = pages.to_string();
    for private in [
        "shop.test",
        "cdn.test",
        "secret",
        "private",
        "Authorization",
    ] {
        assert!(!serialized.contains(private));
    }
    assert_eq!(
        report(entries.clone(), &["--route", "/shop"])
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(!inspect(entries.clone(), &["--route", "/unseen"])
        .status
        .success());
    let output = inspect(entries, &[]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("/shop") && text.contains("runtime.fedcba0123456789.js"));
    assert!(text.lines().any(|line| line
        .split_whitespace()
        .eq(["unknown", "48", "209", "3", "requests"])));
    assert!(!text.contains("secret"));
}

#[test]
fn reports_a_single_module_on_a_return_visit() {
    let output = inspect(
        json!([
            document("return", "/shop"),
            module("return", "rsjs/island/component_row.js", 3, 183)
        ]),
        &["--route", "/shop"],
    );
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    let total = text.lines().last().unwrap();
    assert_eq!(
        total.split_whitespace().collect::<Vec<_>>(),
        ["unknown", "3", "183", "1", "request"]
    );
}

#[test]
fn preserves_unknown_sizes_and_unattributed_requests() {
    let mut cached = module("one", "rsjs-runtime.js", -1, 500);
    cached["response"]["status"] = json!(304);
    cached["response"]["_transferSize"] = json!(87);
    let mut missing = module("one", "rsjs/island/missing.js", -1, -1);
    missing["response"]["_transferSize"] = json!(-1);
    missing["response"]["content"]
        .as_object_mut()
        .unwrap()
        .remove("size");
    let mut failed = module("one", "rsjs-runtime.js", 50, 234);
    failed["response"]["status"] = json!(404);
    let mut iframe = document("two", "/frame");
    iframe["_resourceType"] = json!("document");
    let pages = report(
        json!([
            document("one", "/"),
            cached,
            missing,
            failed,
            document("two", "/parent"),
            iframe,
            module("two", "rsjs-runtime.js", 10, 20),
            module("unknown", "rsjs-runtime.js", 7, 8),
        ]),
        &[],
    );
    assert_eq!(pages[0]["modules"].as_array().unwrap().len(), 2);
    assert_eq!(pages[0]["modules"][0]["body_bytes"], 0);
    assert_eq!(pages[0]["modules"][0]["transfer_bytes"], 87);
    assert!(pages[0]["transfer_bytes"].is_null());
    assert!(pages[0]["body_bytes"].is_null() && pages[0]["decoded_bytes"].is_null());
    assert!(pages[1]["route"].is_null() && pages[2]["route"].is_null());
    assert_eq!(pages[1]["body_bytes"], 10);
    assert_eq!(pages[2]["body_bytes"], 7);
}

#[test]
fn malformed_archive_does_not_echo_its_fields() {
    let mut broken = module("first", "rsjs-runtime.js", 12, 21);
    broken["response"]["bodySize"] = json!("secret");
    let output = inspect(json!([broken]), &[]);
    assert!(!output.status.success());
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.contains("invalid HAR") && !message.contains("secret"));
}

#[test]
fn empty_and_ambiguous_captures_never_imply_a_zero_byte_page() {
    for args in [&[][..], &["--json"]] {
        assert!(!inspect(json!([]), args).status.success());
    }
    let mut page = document("p", "/catalog");
    page.as_object_mut().unwrap().remove("pageref");
    let mut island = module("p", "rsjs/island/rsjs-runtime.js", 2, 3);
    island.as_object_mut().unwrap().remove("pageref");
    let mut fetch = document("p", "/fetched");
    fetch.as_object_mut().unwrap().remove("pageref");
    fetch["_resourceType"] = json!("fetch");
    let pages = report(json!([page, fetch, island]), &[]);
    assert_eq!(pages[0]["route"], "/catalog");
    assert_eq!(pages[0]["modules"][0]["kind"], "module");
    assert_eq!(pages[0]["body_bytes"], 2);
}

#[test]
fn route_registry_does_not_claim_zero_javascript() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("src/pages")).unwrap();
    fs::write(root.path().join("src/pages/about.rs"), "").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_proa"))
        .args(["site", "inspect", "/about", "--json", "--root"])
        .arg(root.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["path"], "/about");
    assert_eq!(report["clientJavaScript"], "unmeasured");
}

#[test]
fn interrupted_subrequests_and_error_pages_preserve_attribution() {
    let mut failed = module("shop", "rsjs-runtime.js", -1, -1);
    failed["response"]["status"] = json!(-1);
    let mut omitted = failed.clone();
    omitted["response"]
        .as_object_mut()
        .unwrap()
        .remove("status");
    let mut missing = document("ambiguous", "/missing");
    missing["response"]["status"] = json!(404);
    let mut error = document("down", "/down");
    error["response"]["status"] = json!(503);
    let mut redirect = document("shop", "/old");
    redirect["response"]["status"] = json!(302);
    let pages = report(
        json!([
            redirect,
            document("shop", "/catalog"),
            failed,
            omitted,
            module("shop", "rsjs-runtime.js", 5, 35),
            missing,
            document("ambiguous", "/frame"),
            module("ambiguous", "rsjs-runtime.js", 7, 42),
            error,
            module("down", "rsjs-runtime.js", 11, 63)
        ]),
        &[],
    );
    assert_eq!(pages[0]["route"], "/catalog");
    assert_eq!(pages[0]["body_bytes"], 5);
    assert!(pages[1]["route"].is_null());
    assert_eq!(pages[1]["body_bytes"], 7);
    assert_eq!(pages[2]["route"], "/down");
    assert_eq!(pages[2]["body_bytes"], 11);
}

#[test]
fn cache_hits_can_have_a_full_body_with_no_transfer() {
    let mut core = module("repeat", "rsjs-runtime.js", 65, 150);
    core["response"]["_transferSize"] = json!(0);
    let mut query = module("repeat", "rsjs-runtime-query.js", 80, 176);
    query["response"]["_transferSize"] = json!(125);
    let pages = report(json!([document("repeat", "/catalog"), core, query]), &[]);
    assert_eq!(pages[0]["transfer_bytes"], 125);
    assert_eq!(pages[0]["modules"][0]["transfer_bytes"], 0);
    assert_eq!(pages[0]["body_bytes"], 145);
    assert_eq!(pages[0]["decoded_bytes"], 326);
}

#[test]
fn html_error_responses_for_assets_do_not_steal_the_document_path() {
    let mut script = module("p", "rsjs-runtime.js", 12, 34);
    script["response"]["status"] = json!(404);
    script["response"]["content"]["mimeType"] = json!("text/html");
    let mut image = document("p", "/favicon.ico");
    image["response"]["status"] = json!(404);
    image["request"]["headers"] = json!([{"name":"Sec-Fetch-Dest","value":"image"}]);
    let pages = report(
        json!([
            document("p", "/catalog"),
            script,
            image,
            module("p", "rsjs/island/row.js", 5, 15)
        ]),
        &["--route", "/catalog"],
    );
    assert_eq!(pages[0]["route"], "/catalog");
    assert_eq!(pages[0]["body_bytes"], 5);
}

#[test]
fn accepts_an_archive_with_a_utf8_byte_order_mark() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("bom.har");
    let bytes = json!({"log": {"entries": [document("one", "/")]}}).to_string();
    fs::write(&file, format!("\u{feff}{bytes}")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_proa"))
        .args(["rsjs", "bytes"])
        .arg(file)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()[0]["route"],
        "/"
    );
}
