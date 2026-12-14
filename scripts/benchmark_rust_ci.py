#!/usr/bin/env python3
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

"""Compare warm Cargo and nextest runs of the full Rust CI test phases."""

from __future__ import annotations

import argparse
import json
import os
import platform
import re
import statistics
import subprocess
import time
import xml.etree.ElementTree as ET
from collections import Counter
from pathlib import Path

import rust_ci

ROOT = rust_ci.ROOT
# Use a private config, never the developer's default nextest profile. Each
# macro crate generates a shared trybuild project under target/tests/trybuild.
CONFIG = """
nextest-version = "0.9.143"

[test-groups]
proa-fixtures = { max-threads = 1 }
rsjs-fixtures = { max-threads = 1 }

[[profile.benchmark.overrides]]
filter = 'package(=proa_macros) & binary(/compile_fail$/)'
test-group = "proa-fixtures"
priority = 100

[[profile.benchmark.overrides]]
filter = 'package(=rsjs_macros) & (binary(=conformance) | binary(=ui) | binary(=component_edges_ui))'
test-group = "rsjs-fixtures"
priority = 100

[profile.benchmark.junit]
report-skipped = "ignored"
"""
# These standalone programs ignore --list, so only Cargo should start them.
STANDALONE = ("proa_og::bench_latency", "proa_og::render_test")

# Keep the binary in the identity. Many binaries have a tests::smoke, for example.
Cases = Counter[tuple[str, str, str]]


def cargo_cases(log: str, binaries: dict[Path, str]) -> Cases:
    """Account for every libtest result, excluding nested trybuild progress."""
    cases = Counter()
    counts = Counter()
    suite = None
    for line in log.splitlines():
        if match := re.fullmatch(r"\s*Running .+? \((.+)\)", line):
            if suite is not None:
                raise ValueError(f"missing libtest summary for {suite}")
            suite = binaries[(ROOT / match[1]).resolve()]
            if suite in STANDALONE:
                cases[suite, "main", "exit-0"] += 1
                suite = None
        elif line.strip().startswith("Doc-tests "):
            suite = line.strip()
        elif match := re.fullmatch(r"test (.+?) \.\.\. (ok|ignored)(?:, .*)?", line):
            name, status = match.groups()
            if name.startswith("tests/") and ".rs" in name:
                continue
            if not suite:
                raise ValueError(f"test without a binary: {line}")
            cases[suite, name.removesuffix(" - should panic"), status] += 1
            counts[status] += 1
        elif match := re.match(
            r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored; "
            r"0 measured; 0 filtered out;",
            line,
        ):
            if counts != Counter(ok=int(match[1]), ignored=int(match[2])):
                raise ValueError(f"unaccounted libtest output for {suite}: {line}")
            counts.clear()
            suite = None
    if not cases or suite is not None:
        raise ValueError("empty or incomplete Cargo report")
    return cases


def nextest_cases(report: Path) -> Cases:
    root = ET.parse(report).getroot()
    cases = Counter()
    if int(root.attrib["failures"]) or int(root.attrib["errors"]):
        raise ValueError(f"failed nextest report: {report}")
    for suite in root.findall("testsuite"):
        for case in suite.findall("testcase"):
            status = "ignored" if case.find("skipped") is not None else "ok"
            cases[suite.attrib["name"], case.attrib["name"], status] += 1
    if not cases or cases.total() != int(root.attrib["tests"]):
        raise ValueError(f"empty or incomplete nextest report: {report}")
    return cases


def phases(plan: dict) -> dict[str, list[str]]:
    # Keep the distinct feature graphs and the explicit rustdoc invocation.
    (libraries,) = rust_ci.commands("libraries", plan)
    integration, docs = rust_ci.commands("integration", plan)
    return {"libraries": libraries, "integration": integration, "doctests": docs}


def capture(*args: str) -> str:
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def discover(command: list[str]) -> dict[Path, str]:
    # Map Cargo's "Running ... (path)" to nextest's stable binary IDs. Listing
    # also builds both sets of test binaries outside the measured interval.
    listing = json.loads(
        capture(
            "cargo",
            "nextest",
            "list",
            "--list-type",
            "binaries-only",
            "--message-format",
            "json",
            *command[2:],
        )
    )
    return {
        Path(info["binary-path"]).resolve(): name
        for name, info in listing["rust-binaries"].items()
    }


def timed(command: list[str], log: Path, threads: int) -> float:
    env = dict(os.environ, RUST_TEST_THREADS=str(threads), CARGO_TERM_COLOR="never")
    with log.open("wb") as stream:
        start = time.monotonic()
        subprocess.run(
            command,
            cwd=ROOT,
            env=env,
            stdout=stream,
            stderr=subprocess.STDOUT,
            check=True,
        )
        return time.monotonic() - start


def run_phase(
    folder: Path,
    phase: str,
    cargo: list[str],
    binaries: dict[Path, str],
    runner: str,
    threads: int,
) -> tuple[Cases, float]:
    log = folder / f"{phase}.log"
    print(f"{folder.name} {phase}", flush=True)
    if runner == "cargo" or "--doc" in cargo:
        elapsed = timed(cargo, log, threads)
        return cargo_cases(log.read_text(errors="replace"), binaries), elapsed

    report = folder / f"{phase}.xml"
    config = folder / f"{phase}.toml"
    config.write_text(
        CONFIG + f"path = {json.dumps(str(report), ensure_ascii=False)}\n"
    )
    command = [
        "cargo",
        "nextest",
        "run",
        "--profile",
        "benchmark",
        "--config-file",
        str(config),
        "--user-config-file",
        "none",
        "--retries",
        "0",
        "--test-threads",
        str(threads),
        *cargo[2:],
    ]
    if phase == "integration":
        exclude = " | ".join(f"binary_id(={name})" for name in STANDALONE)
        command += ["--filterset", f"not ({exclude})"]
    elapsed = timed(command, log, threads)
    cases = nextest_cases(report)
    if phase == "integration":
        # Preserve the CI package and feature graph, including the cost of
        # the extra Cargo invocation in the candidate's wall time.
        if cargo[-2:] != ["--test", "*"]:
            raise ValueError("unexpected CI integration selection")
        standalone = cargo[:-2]
        for name in STANDALONE:
            standalone.extend(["--test", name.split("::")[1]])
        log = folder / "standalone.log"
        elapsed += timed(standalone, log, threads)
        cases.update(cargo_cases(log.read_text(errors="replace"), binaries))
    return cases, elapsed


def schedule(threads: list[int], rounds: int):
    # Alternate which runner goes first at each thread count, then reverse
    # the entire order on even rounds to help expose cache and order effects.
    pairs = [("nextest", "cargo"), ("cargo", "nextest")]
    order = [(r, n) for i, n in enumerate(threads) for r in pairs[i % 2]]
    for i in range(rounds):
        for runner, n in order if i % 2 == 0 else reversed(order):
            yield i + 1, runner, n


def save(path: Path, data) -> None:
    path.write_text(json.dumps(data, indent=2) + "\n")


def benchmark(output: Path, threads: list[int], rounds: int) -> None:
    output.mkdir(parents=True, mode=0o700)
    meta = json.loads(
        capture(
            "cargo",
            "metadata",
            "--locked",
            "--no-deps",
            "--all-features",
            "--format-version=1",
        )
    )
    plan = rust_ci.make_plan(meta, None)
    commands = phases(plan)
    save(
        output / "environment.json",
        {
            "revision": capture("git", "rev-parse", "HEAD"),
            "status": capture("git", "status", "--short"),
            "platform": platform.platform(),
            "cpus": os.cpu_count(),
            "rustc": capture("rustc", "-vV"),
            "cargo": capture("cargo", "-V"),
            "node": capture("node", "-v"),
            "nextest": capture("cargo", "nextest", "--version"),
            # Cargo can resolve these from configuration even with no overrides.
            "target_directory": meta["target_directory"],
            "build_directory": meta["build_directory"],
            "env": {
                key: os.getenv(key)
                for key in (
                    "CARGO_TARGET_DIR",
                    "CARGO_BUILD_BUILD_DIR",
                    "CARGO_BUILD_JOBS",
                    "CARGO_INCREMENTAL",
                    "CARGO_NET_OFFLINE",
                    "CARGO_PROFILE_DEV_DEBUG",
                    "CARGO_PROFILE_TEST_DEBUG",
                    "RUSTC",
                    "RUSTC_WRAPPER",
                    "RUSTC_WORKSPACE_WRAPPER",
                    "RUSTFLAGS",
                    "CARGO_ENCODED_RUSTFLAGS",
                )
            },
            "plan": plan,
            "commands": commands,
            "threads": threads,
            "rounds": rounds,
        },
    )
    reference = {}
    binaries = {}
    warmup = output / "warmup"
    warmup.mkdir()
    for phase, command in commands.items():
        binaries[phase] = {} if "--doc" in command else discover(command)
        reference[phase], _ = run_phase(
            warmup, phase, command, binaries[phase], "cargo", threads[0]
        )
    save(
        output / "inventory.json",
        {phase: sorted(cases.elements()) for phase, cases in reference.items()},
    )

    samples = []
    for index, runner, count in schedule(threads, rounds):
        folder = output / f"{index}-{runner}-{count}"
        folder.mkdir()
        seconds = {}
        for phase, command in commands.items():
            cases, seconds[phase] = run_phase(
                folder, phase, command, binaries[phase], runner, count
            )
            expected = reference[phase]
            if cases != expected:
                raise ValueError(
                    f"{folder.name} {phase} coverage mismatch: "
                    f"missing {(expected - cases).most_common(5)}, "
                    f"extra {(cases - expected).most_common(5)}"
                )
        total = sum(seconds.values())
        samples.append(
            {
                "round": index,
                "runner": runner,
                "threads": count,
                "seconds": seconds,
                "total": total,
            }
        )
        save(output / "samples.json", samples)
        print(f"{folder.name}: {total:.2f}s, inventory matched", flush=True)
    for count in threads:
        for runner in ("cargo", "nextest"):
            times = [
                s["total"]
                for s in samples
                if (s["runner"], s["threads"]) == (runner, count)
            ]
            print(
                f"{runner} {count} threads: median {statistics.median(times):.2f}s, "
                f"max {max(times):.2f}s, n={len(times)}"
            )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output", type=Path, required=True, help="new directory for raw results"
    )
    parser.add_argument("--threads", type=int, nargs="+", default=[4, 8, 12])
    parser.add_argument("--rounds", type=int, default=2)
    args = parser.parse_args()
    if (
        args.rounds < 1
        or min(args.threads) < 1
        or len(set(args.threads)) != len(args.threads)
    ):
        parser.error("use positive rounds and distinct positive thread counts")
    benchmark(args.output.resolve(), args.threads, args.rounds)


if __name__ == "__main__":
    main()
