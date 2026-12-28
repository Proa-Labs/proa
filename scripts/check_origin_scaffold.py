#!/usr/bin/env python3
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

"""Generate and test one packaged starter or all three."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time
import tomllib
import urllib.error
import urllib.request

from check_registry_install import generate_additions, inject_first_island, smoke_http

ROOT = Path(__file__).resolve().parents[1]


def run(arguments, cwd, environment):
    print("$ " + " ".join(map(str, arguments)), flush=True)
    subprocess.run(arguments, cwd=cwd, env=environment, check=True)


def workspace_manifest(source, packages, workspace_dependencies):
    dependencies = tomllib.loads(source)
    # Use checkout paths for Proa and workspace settings for registry
    # dependencies (including rustls rather than native TLS).
    for section in ("dependencies", "build-dependencies", "dev-dependencies"):
        for name, spec in dependencies.get(section, {}).items():
            options = dict(spec) if isinstance(spec, dict) else {"version": spec}
            if name in packages:
                options.pop("version", None)
                options["path"] = str(packages[name])
            elif name in workspace_dependencies:
                shared = workspace_dependencies[name]
                shared = dict(shared) if isinstance(shared, dict) else {"version": shared}
                features = sorted(set(shared.get("features", [])) | set(options.get("features", [])))
                options = shared
                if features:
                    options["features"] = features
            else:
                continue
            fields = ", ".join(f"{key} = {json.dumps(value)}" for key, value in options.items())
            dependency = r"(?m)^" + re.escape(name) + r"\s*=.*$"
            source = re.sub(
                rf"(?ms)(^\[{section}\]\n)(.*?)(?=^\[|\Z)",
                lambda table: table[1] + re.sub(
                    dependency, lambda _: f"{name} = {{ {fields} }}", table[2]),
                source,
            )
    return source + "\n[workspace]\n"


def use_workspace(project, packages, workspace_dependencies):
    """Build a generated project with this checkout's compiler, crates, and lock."""
    # This lane tests the workspace compiler, while registry acceptance
    # separately exercises the generated minimum-supported toolchain.
    (project / "rust-toolchain.toml").write_bytes((ROOT / "rust-toolchain.toml").read_bytes())
    manifest = project / "Cargo.toml"
    manifest.write_text(workspace_manifest(manifest.read_text(), packages, workspace_dependencies))
    # Keep the workspace's dependency versions: CI fetches this exact lock
    # before running acceptance, including on runners with an empty cache.
    (project / "Cargo.lock").write_bytes((ROOT / "Cargo.lock").read_bytes())


def first_island_acceptance(cli, work, environment, packages, workspace_dependencies):
    """Add one RSJS island to the default application, then check, build, and test it."""
    run([cli, "new", "site", "first-island", "--no-git"], work, environment)
    project = work / "first-island"
    use_workspace(project, packages, workspace_dependencies)
    inject_first_island(project)
    # Resolve the generated root package against the pinned workspace dependencies.
    run(["cargo", "tree", "--offline", "--depth", "0"], project, environment)
    run([cli, "check", "--root", project, "--locked"], project, environment)
    # Cargo also builds the application for integration tests. Build it on its
    # own first so RSJS records the binary's exact artifact set. Otherwise a
    # subsequent build sees fresh artifacts but no matching descriptor snapshot
    # and has to rebuild the entire shared descriptor target.
    artifact = work / ("first-island-server.exe" if os.name == "nt" else "first-island-server")
    run([cli, "build", "--root", project, "--locked", "--profile", "dev",
         "--artifact-out", artifact], project, environment)
    # Exercise the release check before publication, using just the starter routes.
    smoke_http(artifact, project, environment, "app", generated_routes=False)
    run([cli, "test", "--root", project, "--locked"], project, environment)


def bundle_acceptance(cli, project, work, environment, *, dev_bundle=False):
    """Build the deployable output and prove a static host could serve it.

    Every URL under `/_proa/` that the running server answers must be a file
    at that same path in the bundle, with the same bytes. That is the whole
    contract of the output directory.
    """
    out = work / "out"
    # The generated additions are not formatted; this lane is about the output.
    profile = ["--profile", "dev"] if dev_bundle else []
    run([cli, "build", "--locked", "--no-check", *profile, "--artifact-out", out / "app"],
        project, environment)
    bundle = out / "app.assets"
    public = bundle / "public"
    assert sorted(path.name for path in bundle.iterdir()) == [
        ".proa-assets", "manifest.json", "public"], sorted(bundle.iterdir())
    manifest = json.loads((bundle / "manifest.json").read_text())
    assert manifest["layout"] == "bundle", manifest["layout"]
    # The modules were exported from the executable without running `main`.
    modules = manifest["framework"]
    assert "rsjs-runtime.js" in modules and any(
        name.startswith("rsjs/island/") for name in modules), sorted(modules)
    fonts = sorted((public / "_proa/immutable/fonts").glob("*.woff2"))
    assert fonts and all(re.search(r"\.[0-9a-f]{16}\.woff2$", font.name) for font in fonts), fonts

    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    base = f"http://127.0.0.1:{port}"
    # Started from an empty directory, with no variable naming the bundle.
    empty = work / "empty"
    empty.mkdir()
    server_environment = {
        key: value for key, value in environment.items() if key != "PROA_PUBLIC_ASSETS"
    } | {"PROA_HOST": "127.0.0.1", "PORT": str(port)}
    with (work / "bundle-server.log").open("w") as log:
        server = subprocess.Popen([out / "app"], cwd=empty, env=server_environment,
                                  stdout=log, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 30
            while True:
                assert server.poll() is None, (work / "bundle-server.log").read_text()
                try:
                    urllib.request.urlopen(base + "/healthz", timeout=2).close()
                    break
                except (urllib.error.URLError, TimeoutError):
                    assert time.monotonic() < deadline, "server did not start"
                    time.sleep(0.1)
            with urllib.request.urlopen(base + "/", timeout=60) as response:
                html = response.read().decode()
            linked = sorted(set(re.findall(r'(?:href|src)="(/_proa/[^"?#]+)', html)))
            linked += sorted(set(re.findall(r"url\((/_proa/[^)?#]+)\)", html)))
            assert any("/rsjs/runtime." in url for url in linked), linked
            assert any("/fonts/" in url for url in linked), linked
            assert any(re.search(r"/styles\.[0-9a-f]{16}\.css$", url) for url in linked), linked
            for url in linked:
                with urllib.request.urlopen(base + url, timeout=30) as response:
                    served = response.read()
                    cache = response.headers.get("Cache-Control", "")
                stored = public / url.lstrip("/")
                assert stored.is_file(), f"{url} is served but is not in the bundle"
                assert stored.read_bytes() == served, f"{url} differs from the bundle"
                expected = "immutable" if "/_proa/immutable/" in url else "no-cache"
                assert expected in cache, (url, cache)
            print(f"bundle serves {len(linked)} linked files from {public}", flush=True)
        finally:
            server.terminate()
            server.wait(timeout=30)


def origin_acceptance(cli, work, environment, packages, workspace_dependencies, *,
                      dev_bundle, origin_only):
    run([cli, "new", "site", "origin-atlas", "--template", "origin", "--no-git"], work, environment)
    project = work / "origin-atlas"
    use_workspace(project, packages, workspace_dependencies)
    # Reuse the canonical font fixtures so this lane needs no font CDN.
    template = ROOT / "proa_cli/src/site_scaffold/templates/origin"
    shutil.copy2(template / "proa-fonts.lock", project / "proa-fonts.lock")
    shutil.copytree(template / "public/fonts", project / "public/fonts", dirs_exist_ok=True)
    generate_additions(cli, project, environment, "origin")
    run(["cargo", "tree", "--offline", "--depth", "0"], project, environment)
    if origin_only != "bundle":
        run(["cargo", "test", "--locked", "--lib"], project, environment)
    # When the build and test share a target, snapshot the standalone
    # binary before the integration test builds a different artifact set.
    if origin_only != "tests":
        bundle_acceptance(cli, project, work, environment, dev_bundle=dev_bundle)
    if origin_only != "bundle":
        run([cli, "test", "--root", project, "--locked", "--test", "atlas"], project, environment)


def marketing_acceptance(cli, work, environment, packages, workspace_dependencies):
    run([cli, "new", "site", "generated-site", "--template", "marketing", "--no-git"], work, environment)
    project = work / "generated-site"
    use_workspace(project, packages, workspace_dependencies)
    generate_additions(cli, project, environment, "marketing")
    run(["cargo", "tree", "--offline", "--depth", "0"], project, environment)
    run(["cargo", "check", "--locked", "--all-targets"], project, environment)
    unmanaged = {key: value for key, value in environment.items() if key != "PROA_PUBLIC_ASSETS"}
    run(["cargo", "test", "--locked", "--test", "representations"], project, unmanaged)
    run([cli, "test", "--root", project, "--locked", "--test", "representations"], project, unmanaged)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--app", choices=("origin", "marketing", "first-island"),
                        help="Run only this starter. By default all three run in order.")
    parser.add_argument("--origin-only", choices=("tests", "bundle"),
                        help="Run one half of the optimized ORIGIN check in isolation.")
    parser.add_argument("--dev-bundle", action="store_true",
                        help="Verify the ORIGIN export with the dev profile instead of release.")
    args = parser.parse_args(argv)
    if args.origin_only and (args.app != "origin" or args.dev_bundle):
        parser.error("--origin-only requires --app origin without --dev-bundle")
    cli = args.cli.resolve()
    environment = os.environ | {"CARGO_TARGET_DIR": str(
        (ROOT / os.environ.get("CARGO_TARGET_DIR", "target")).resolve())}
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version=1"], cwd=ROOT))
    packages = {p["name"]: Path(p["manifest_path"]).parent for p in metadata["packages"]}
    workspace_dependencies = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["dependencies"]
    with tempfile.TemporaryDirectory(prefix="proa-origin-") as temporary:
        work = Path(temporary).resolve()
        if args.app is None or args.app == "origin":
            origin_acceptance(cli, work, environment, packages, workspace_dependencies,
                              dev_bundle=args.dev_bundle, origin_only=args.origin_only)
        if args.app is None or args.app == "marketing":
            marketing_acceptance(cli, work, environment, packages, workspace_dependencies)
        if args.app is None or args.app == "first-island":
            first_island_acceptance(cli, work, environment, packages, workspace_dependencies)


if __name__ == "__main__":
    main()
