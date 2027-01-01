#!/usr/bin/env python3
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

"""Compile the source printed in checked MDX fences. Link browser examples through the candidate CLI."""

import argparse
from collections import defaultdict
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
DOCS = ROOT / "proa_marketing/src/docs"
CODE = re.compile(r'^```(\w+)([^\n]*)\n(.*?)^```[ \t]*$', re.M | re.S)
CHECK = re.compile(r'\bcheck="(\w+(?:/\w+)*)"')

# Check the guide against these arguments. Never execute shell text from MDX.
ROUTER_DEPS = (
    ("proa", "--features", "axum"),
    ("axum@0.8",),
    ("tokio@1", "--features", "macros,net,rt-multi-thread"),
)


def check_corpus(project, env):
    project.mkdir()
    checker = ROOT / "scripts/check_docs_snippet_syntax.rs"
    syn_version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["dependencies"]["syn"]["version"]
    (project / "Cargo.toml").write_text(
        '[workspace]\n[package]\nname="doc-syntax"\nversion="0.0.0"\nedition="2024"\n'
        + '[[bin]]\nname="doc-syntax"\npath=' + json.dumps(str(checker))
        + '\n[dependencies]\nsyn={version=' + json.dumps(syn_version) + ', features=["full", "visit"]}\nquote="1"\n'
        + 'proa_dsl={path=' + json.dumps(str(ROOT / "proa_dsl")) + '}\n'
    )
    versions = {name: tomllib.loads((ROOT / directory / "Cargo.toml").read_text())["package"]["version"]
                for name, directory in (("proa", "proa"), ("rsjs", "rsjs"), ("proa-cli", "proa_cli"))}
    snippets = project / "snippets"
    snippets.mkdir()
    hooks = {}
    count = 0
    for page in sorted(DOCS.rglob("*.mdx")):
        content = page.read_text()
        for block in CODE.finditer(content):
            language, attrs, body = block.groups()
            line = content.count("\n", 0, block.start()) + 1
            location = f"{page.relative_to(DOCS)}:{line}"
            if language == "toml":
                for name, version in re.findall(
                    r'^\s*(proa|rsjs|proa-cli)\s*=\s*(?:\{\s*version\s*=\s*)?"=?([0-9.]+)"', body, re.M
                ):
                    if versions[name].split(".")[:len(version.split("."))] != version.split("."):
                        raise ValueError(f"{location}: {name} {version} is stale (candidate {versions[name]})")
            if language != "rust":
                continue
            if re.search(r'FrameworkBuilder::[^;{}]*?\.build\s*\(', body, re.S):
                raise ValueError(f"{location}: use FrameworkBuilder::try_build()")
            if "DISCOVERY_LINKS" in body:
                raise ValueError(f"{location}: the internal DISCOVERY_LINKS constant is unavailable to applications")
            source = snippets / ("-".join(page.relative_to(DOCS).with_suffix("").parts) + f"-L{line}.rs")
            source.write_text(body)
            if 'filename="render_head"' in attrs:
                name = source.stem.replace("-", "_").lower()
                hooks[name] = ["use proa::*;\nfn render_head(cx: &mut WebContext) -> Result<(), WriteError> {\n"
                               + body + "\nOk(())\n}\n"]
            count += 1
    # A reader should get a description both in Markdown and when opening
    # a routing diagram directly.
    for topic in ("routing", "layouts-and-pages", "page-caching"):
        page = DOCS / "framework" / f"{topic}.mdx"
        for alt, name in re.findall(r"!\[([^\]]*)\]\((public/images/docs/[^)]+\.svg)\)", page.read_text()):
            if not alt.strip():
                raise ValueError(f"{page}: {name} needs alt text")
            diagram = ET.parse(ROOT / "proa_marketing" / name)
            for tag in ("title", "desc"):
                if not diagram.findtext(f"{{*}}{tag}", "").strip():
                    raise ValueError(f"{name} needs an accessible {tag}")
    print(f"Checking Rust syntax in {count} documented fences", flush=True)
    subprocess.run(["cargo", "test", "--quiet"], cwd=project, env=env, check=True)
    subprocess.run(["cargo", "run", "--quiet", "--", snippets, project], cwd=project, env=env, check=True)
    print(f"Compiling {len(hooks)} documented render_head bodies", flush=True)
    hooks["documented_imports"] = ["#![allow(unused_imports)]\n" + (project / "app-imports.rs").read_text()]
    return hooks, (project / "config-imports.rs").read_text()


def check(project, group, modules, dependencies, cli, env, config_imports=""):
    source = project / "src"
    source.mkdir(parents=True)
    children = defaultdict(set)
    for module, blocks in modules.items():
        parts = module.split("/")
        path = source.joinpath(*parts).with_suffix(".rs")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("\n".join(blocks))
        for index, part in enumerate(parts):
            children[tuple(parts[:index])].add(part)
    for parent, names in children.items():
        declarations = "".join(f"pub(crate) mod {name};\n" for name in sorted(names))
        if parent:
            source.joinpath(*parent, "mod.rs").write_text(declarations)
        else:
            (source / "main.rs").write_text("#![allow(dead_code)]\n" + declarations + "fn main() {}\n")
    (project / "Cargo.toml").write_text(
        f'[workspace]\n[package]\nname = "{group}"\nversion = "0.0.0"\nedition = "2024"\n'
        + "[dependencies]\n" + dependencies
    )
    if group in {"doc-islands", "doc-queries", "doc-readme"}:
        (project / "proa.config.rs").write_text(
            '#![allow(unused_imports)]\n' + config_imports + '\nuse proa::config::{ApplicationConfig, Config, Result};\n'
            'pub async fn config() -> Result<Config> { Ok(Config { application: Some('
            'ApplicationConfig { binary: ' + json.dumps(group) + ', ..Default::default() }), ..Config::default() }) }\n'
        )
        command = [str(cli), "build", "--no-check", "--profile", "dev"]
    else:
        command = ["cargo", "check"]
    print(f"{group}: compiling {', '.join(sorted(modules))}", flush=True)
    subprocess.run(command, cwd=project, env=env, check=True)


def check_page_router(workspace, files, pages, env):
    expected = {"src/main.rs", "src/app/mod.rs", *pages}
    if files.keys() != expected:
        raise ValueError(f"Page router guide has unexpected or missing files: {sorted(expected ^ files.keys())}")

    # Keep cargo new from adding the example to the repository workspace.
    (workspace / "Cargo.toml").write_text('[workspace]\nresolver = "3"\n')
    subprocess.run(["cargo", "new", "projects", "--bin", "--vcs", "none"], cwd=workspace, env=env, check=True)
    project = workspace / "projects"
    (project / "src/app").mkdir()
    for args in ROUTER_DEPS:
        subprocess.run(["cargo", "add", *args], cwd=project, env=env, check=True)
    for name, body in files.items():
        (project / name).write_text(body)

    def locked_proa():
        packages = tomllib.loads((workspace / "Cargo.lock").read_text())["package"]
        return next(package for package in packages if package["name"] == "proa")

    released = locked_proa()
    if released.get("source") != "registry+https://github.com/rust-lang/crates.io-index":
        raise ValueError("Expected the Page router guide to use proa from crates.io")
    print(f"Checking {', '.join(sorted(pages))} with proa {released['version']} and the checkout", flush=True)
    # Follow the guide's one-line substitution only for the two releases
    # that have PageRoutes but predate FrameworkBuilder::with_routes.
    main = files["src/main.rs"]
    if released["version"] in {"0.4.6", "0.4.7"}:
        current = ".with_routes(app::routes())"
        legacy = ".with_dynamic_routes(app::routes())"
        guide = (DOCS / "framework/page-router.mdx").read_text()
        if main.count(current) != 1 or f"`{legacy}`" not in guide:
            raise ValueError("Missing Page router guide substitution for Proa 0.4.6 and 0.4.7")
        (project / "src/main.rs").write_text(main.replace(current, legacy))
    subprocess.run(["cargo", "check", "--locked"], cwd=project, env=env, check=True)
    (project / "src/main.rs").write_text(main)

    # Switch only the temporary project to the checkout. A [patch] could
    # silently leave the published crate in use on a new minor version.
    subprocess.run(["cargo", "add", "--path", ROOT / "proa"], cwd=project, env=env, check=True)
    if "source" in locked_proa():
        raise ValueError("Cargo did not select the local proa candidate for the Page router guide")
    subprocess.run(["cargo", "check", "--locked"], cwd=project, env=env, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, required=True)
    args = parser.parse_args()
    router_setups = []
    router_files = {}
    walkthroughs = {"shop": {}, "formats": {}}
    server_data = {"data/loader", "data/product", "components/product_page", "app/products"}
    groups = {name: defaultdict(list) for name in ("doc-islands", "doc-queries", "doc-framework")}
    for page in sorted(DOCS.rglob("*.mdx")):
        for language, attrs, body in CODE.findall(page.read_text()):
            if not (checked := CHECK.search(attrs)):
                continue
            name = checked[1]
            group, _, module = name.partition("/")
            if group in walkthroughs or page == DOCS / "framework/page-router.mdx":
                files = walkthroughs.get(group, router_files)
                if language == "bash" and name == "setup":
                    router_setups.append(body.splitlines())
                    continue
                if language == "rust":
                    filename = f"src/app/{module}.rs" if group in walkthroughs else f"src/{name}.rs"
                else:
                    raise ValueError(f"{page}: unexpected example {name}")
                if f'filename="{filename}"' not in attrs:
                    raise ValueError(f"{page}: {name} should print the checked path {filename}")
                if filename in files:
                    raise ValueError(f"{page}: duplicate example {filename}")
                files[filename] = body
                continue
            if name.startswith("service/"):
                continue  # Each service guide compiles with its own documented dependencies.
            if language != "rust":
                raise ValueError(f"{page}: {name} must be a Rust example")
            if page.stem == "errors" or name == "live_server" or name in server_data:
                groups["doc-framework"][name].append(body)
            elif page.stem in {"data-loading", "queries-mutations", "live-queries"} or name == "islands_stock_price":
                # Keep data models and the components that import them together.
                groups["doc-queries"][name].append(body)
            else:
                groups["doc-islands"][name].append(body)

    setup = ["cargo new projects --bin", "cd projects", "mkdir src/app"]
    setup.extend("cargo add " + " ".join(args) for args in ROUTER_DEPS)
    if router_setups != [setup]:
        raise ValueError("Expected one checked Page router setup with these commands:\n" + "\n".join(setup))

    # Keep the low-level README dependencies out of the facade-only guide build.
    readme = (ROOT / "rsjs/README.md").read_text()
    quick_start = re.search(r"^## Quick start\s+```rust(?:,ignore)?\n(.*?)^```", readme, re.M | re.S)
    if not quick_start:
        raise ValueError("Missing Rust quick start in rsjs/README.md")
    readme_modules = {"readme_counter": [quick_start[1]]}

    # Renaming a fence must not silently remove the regression from CI.
    for group, expected in [
        ("doc-islands", {
            "intro_islands", "islands_inputs", "islands_children", "workbench", "shipping",
            "search_preview", "results", "pricing_helpers", "subtotal_helper", "accessibility_controls",
        }),
        ("doc-queries", {"islands_stock_price", "components/stock_tile", "cart", "queue", "live_count", "live_receipt"}),
        ("doc-framework", {"live_server", "not_found"} | server_data),
    ]:
        if missing := expected.difference(groups[group]):
            raise ValueError(f"{group} missing checked examples: {sorted(missing)}")

    # The Page and the browser query share the guide's Product definition.
    groups["doc-queries"]["data/product"] = groups["doc-framework"]["data/product"]
    libraries = f'proa = {{ path = {json.dumps(str(ROOT / "proa"))} }}\n'
    readme_deps = libraries + "".join(
        f'{name} = {{ path = {json.dumps(str(ROOT / name))} }}\n'
        for name in ("rsjs", "proa_core", "proa_macros")
    )
    query_deps = libraries + 'serde = { version = "1", features = ["derive"] }\n'
    framework_deps = 'axum = { version = "0.8" }\nfutures = { version = "0.3" }\nserde = { version = "1", features = ["derive"] }\n' + "\n".join(
        f'{name} = {{path = {json.dumps(str(ROOT / directory))}, features = {json.dumps(features)}}}'
        for name, directory, features in (
            ("proa", "proa", ["axum", "actions", "rt-tokio"]),
            ("proa_docs", "proa_docs/proa_docs", ["axum"]), ("proa_docs_build", "proa_docs/proa_docs_build", []),
            ("proa_fonts", "proa_fonts/proa_fonts", []), ("proa_fonts_macros", "proa_fonts/proa_fonts_macros", []),
            ("proa_third_party", "proa_third_party", []),
        )
    )
    env = os.environ.copy()
    # Keep generated workspaces under the checkout so rustup uses its compiler pin.
    scratch = ROOT / "target"
    scratch.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=scratch, prefix="proa-doc-examples-") as tmp:
        project = Path(tmp)
        env["CARGO_TARGET_DIR"] = str(Path(env.get("CARGO_TARGET_DIR", project / "target")).resolve())
        hooks, config_imports = check_corpus(project / "syntax", env)
        shared = {"src/app/layout.rs", "src/app/document.rs"}
        check_page_router(project, router_files, shared | {"src/app/project.rs"}, env)
        # Each walkthrough reuses the guide's setup and main.rs. Compile
        # it in a fresh tree so no modules from the previous example leak in.
        for group, expected in [
            ("shop", shared | {"src/app/catalog.rs", "src/app/product.rs"}),
            ("formats", {"src/app/guide.rs", "src/app/issue.rs"}),
        ]:
            with tempfile.TemporaryDirectory(dir=scratch, prefix=f"proa-doc-{group}-") as root:
                files = walkthroughs[group]
                files["src/main.rs"] = router_files["src/main.rs"]
                check_page_router(Path(root), files, expected, env)
        groups["doc-framework"].update(hooks)
        check(project / "framework", "doc-framework", groups["doc-framework"], framework_deps, args.cli.resolve(), env)
        # This linked workspace has a fresh path each run. Remove its
        # path-specific caches when the generated project goes away.
        env["CARGO_TARGET_DIR"] = str(project / "target")
        check(project / "islands", "doc-islands", groups["doc-islands"], libraries, args.cli.resolve(), env, config_imports)
        check(project / "queries", "doc-queries", groups["doc-queries"], query_deps, args.cli.resolve(), env)
        check(project / "readme", "doc-readme", readme_modules, readme_deps, args.cli.resolve(), env)


if __name__ == "__main__":
    main()
