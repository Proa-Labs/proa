#!/usr/bin/env python3
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

"""Exercise the compile-pass corpus through both Cargo and the linked RSJS compiler."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
CORPUS = ROOT / "rsjs_macros/tests/ui/conformance"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, required=True)
    cli = parser.parse_args().cli.resolve(strict=True)
    cases = sorted((CORPUS / "pass").glob("*.rs"))
    if not cases:
        raise SystemExit("No RSJS compile-pass fixtures found")
    # One binary keeps CI to a single pair of descriptor and final Cargo
    # invocations. Each fixture gets its own module, including its support types.
    with tempfile.TemporaryDirectory(prefix="rsjs-link-") as tmp:
        project = Path(tmp)
        source = project / "src"
        source.mkdir()
        shutil.copy(ROOT / "Cargo.lock", project)
        shutil.copy(ROOT / "rust-toolchain.toml", project)
        shutil.copy(CORPUS / "support.rs", source)
        shutil.copytree(CORPUS / "pass", source / "pass")
        modules = "".join(f'#[path = "pass/{case.name}"] mod case_{case.stem};\n' for case in cases)
        (source / "main.rs").write_text("#![allow(dead_code)]\n" + modules + "fn main() {}\n")
        dependencies = "".join(
            f'{name} = {{ path = {json.dumps(str(ROOT / name))} }}\n'
            for name in ("proa_core", "proa_macros", "rsjs")
        )
        (project / "Cargo.toml").write_text(
            '[workspace]\n[package]\nname = "rsjs_pass"\nversion = "0.0.0"\nedition = "2024"\n'
            '[dependencies]\nserde = { version = "1", features = ["derive"] }\n' + dependencies
        )
        env = os.environ.copy()
        env["CARGO_TARGET_DIR"] = str(Path(env.get("CARGO_TARGET_DIR", ROOT / "target")).resolve())
        subprocess.run(["cargo", "check"], cwd=project, env=env, check=True)
        # Remove path-specific linked caches with this temporary workspace.
        env["CARGO_TARGET_DIR"] = str(project / "target")
        subprocess.run(
            [cli, "build", "--profile", "dev", "--no-check", "--no-assets"],
            cwd=project, env=env, check=True,
        )
        print(f"Compiled and linked {len(cases)} RSJS compile-pass fixtures")


if __name__ == "__main__":
    main()
