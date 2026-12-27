# Historical marketing image measurements

These results describe the Cloud Build workers used in October 2026.
For new measurements use the [GitHub Actions workflow](../../../.github/workflows/marketing-benchmark.yml).
The worker type affects timings, so record a new baseline before comparing changes.

## Native measurements, 2026-10-15

The initial profile sweep used native `E2_HIGHCPU_8` workers, Rust 1.95.0,
application optimization level 3, and descriptor policy 5. Times below include
CSS generation, source reconciliation, CLI compilation, and the linked build;
they exclude worker setup, cache transfer, image packaging, and rollout.

| Codegen units | LTO | Cold | No-op | One href edit |
|---|---|---:|---:|---:|
| 1 | thin | 14m38s | 14.6s | 11m14s |
| 8 | thin | 14m57s | 29.1s | 8m46s |
| 16 | thin | 10m35s | 17.2s | 6m26s |
| 16 | false (local ThinLTO) | 13m00s | 24.2s | 7m15s |
| 16 | off | 7m22s | 9.3s | 3m33s |

Workers varied substantially. This sweep identifies candidates, and does not
establish render-performance equivalence across profiles. Build IDs, in the
table's row order: `346c5683-aa8e-4737-9811-8ae35be865ab`,
`8e00c1e1-a61d-407f-b2c4-b6e9ebf9d05e`,
`59d7e8eb-56c3-4482-aac1-c044c1f2ad96`,
`7e54010e-8179-4d2d-ac6c-e7b942c4fe54`, and
`314232a6-b974-44db-9fad-a086d410b27b`.

The reviewed descriptor policy 6 preserves the original assertion cfg. Its
CGU16/ThinLTO cold build took **9m50s** on an AMD EPYC 7B12 worker. A new worker
restored the full archive and rebuilt one authored href in **5m22s**, reusing
309/310 descriptor artifacts and 306/310 final artifacts; the CLI took 1.3s.
Those four final rebuilds remain the existing global RSJS invalidation behavior.
Cold build: `851e3fda-909f-45d5-9535-17bcc1ff7801`; fresh-worker build:
`f42e19aa-2a3c-4a0b-b308-d429282a6dde`.
The descriptor phase fell from 8m41s to 1m06s; final optimized compilation was
6m32s before and 6m39s after. The earlier whole-build baseline took 17m16s
(`e4c190b5-70fe-403d-adb0-59fc84173243`).

That CGU16 image was deployed by its exact digest to an isolated Railway
environment in **15.4s**. Public HTTP checks covered health, four routes,
16 browser assets, and Proa/Node/Bun rendering. Browser checks exercised homepage
mouse/keyboard tab navigation and ESPN panel hydration. Production switches to
this release path only after the PR is merged and main's validation gate passes.

The final policy-6 runtime comparison put the exact CGU16 binary from build
`851e3fda-909f-45d5-9535-17bcc1ff7801` and a freshly compiled CGU1 binary on
one Intel Xeon 2.20GHz worker. Three rounds alternated execution order, with 1,000 measured samples
per page per binary per round. Median render times across rounds were:

| Workload | CGU1, microseconds | CGU16, microseconds |
|---|---:|---:|
| eBay SRP | 339.027 | 323.402 |
| Nike catalog | 56.105 | 55.183 |
| Nike PDP | 10.392 | 10.314 |
| ESPN gamecast | 23.494 | 22.815 |
| GitHub PR diff | 70.493 | 70.357 |

CGU16 matched or improved median rendering on all five workloads in this
comparison. CI therefore uses **optimization level 3, CGU16, and full ThinLTO**;
the workspace's release defaults for other commands remain unchanged. Separate
workers' SSR deltas did not reproduce in this controlled comparison. Comparison
build: `fe700146-5b34-429e-8084-b116b2c9491e`; raw rounds and binary checksums are
under its `report/control` directory in the private cache bucket.

The five-minute warm compilation target remains unmet: the measured fresh-worker
edit took 5m22s, and overall commit-to-production latency also includes the
existing CI validation gate. Narrowing global RSJS invalidation is separate
work; this change deliberately preserves the existing unit-map/plan witnesses.

## Native overhead validation, 2026-10-17

The measurements in this section used source based on `9aa8c63`, before
`0c1034d` deferred descriptor policy 6. They are infrastructure and exploratory
profile evidence, not current-policy latency promises. The active branch
retains main's descriptor policy 4 and uses a separate compiler cache namespace.

A fresh `E2_HIGHCPU_8` worker restored the complete archive and rebuilt one
intro-video href using the baked tools and registry layer cache. The complete
release passed revision-header, HTTP, Node/Bun companion and Playwright checks,
then published its validation image. Build:
`7ae6bf56-ccf0-40a4-8d4a-3f75212fa153`.

| Step | Elapsed |
|---|---:|
| Restore | 1m03s |
| Compile, including CSS, CLI and linked application | 4m50s |
| Save archive | 1m23s |
| Package | 21s |
| Smoke checks | 9s |
| Publish image | 7s |

Save overlaps packaging and smoke testing, so these rows must not be summed.
Worker start to published image was **7m32s**, or **8m13s** from submission
including its queue. This excludes GitHub job setup, the parallel CI gate and
Railway rollout. The CLI reused its artifacts in 1.1s, the descriptor phase in
6.8s, and final optimized compilation took 4m29s. This is one observation,
not a guarantee that compilation always stays below five minutes. The earlier
native build `894a57a2-52b0-4490-aaf7-3b76dbe17206` rebuilt the CLI and more
application artifacts and is not a matched warm baseline.

Separate fresh-worker packaging checks reused a previously verified binary and
assets while changing only revision metadata. Cold packaging took 36s; warm
runs took 48s and 10.7s, with all dependency layers cached. The slower warm run
spent 26s exporting the registry cache. All three passed non-root permission,
HTTP, companion and browser checks. This confirms intermediate-layer reuse;
registry and worker variance still affect total packaging time. Builds:
`e41b723d-56f2-4a9b-a09a-39958a4f90f9`,
`12c0e3e5-4fbd-474c-918b-3c6da72d8262`, and
`9bfe9ebb-178c-4419-81b8-d966d01c92b7`.

The same pre-deferral source archive was benchmarked with baked compile tools.
Compilation totals below include CSS, source reconciliation, CLI and linked
application builds, excluding cache transfer, packaging and rollout.

| Worker / profile | Cold | No-op | One href edit |
|---|---:|---:|---:|
| 8 CPUs, CGU16 ThinLTO | 8m56s | 12.7s | 5m19s |
| 8 CPUs, CGU16 LTO off | 7m16s | 8.5s | 3m21s |
| 32 CPUs, CGU16 ThinLTO | 10m00s | 14.2s | 6m45s |

The 8-CPU worker was an AMD EPYC 7B12; the 32-CPU worker was an Intel Xeon
2.20GHz. This is not an isolated core-scaling experiment. The larger machine
showed no benefit in this trial and has four times the
[per-minute compute price](https://cloud.google.com/build/pricing), so the
release configuration retains 8 CPUs. Builds:
`39233176-dcdf-47d6-a1ba-311542b64fa4` (8 CPUs) and
`8733862b-71b3-4976-88f5-3e54f8ad60d1` (32 CPUs).

The 8-CPU worker then compared its exact ThinLTO and LTO-off binaries in three
alternating rounds, with 100 warmups and 1,000 measurements per page per round.
Values below are medians across rounds, including median-of-round-p95 values.

| Workload | ThinLTO median, us | Off median, us | Median change | p95 change |
|---|---:|---:|---:|---:|
| eBay SRP | 203.091 | 210.740 | +3.77% | +1.29% |
| Nike catalog | 37.420 | 62.040 | +65.80% | +51.13% |
| Nike PDP | 7.980 | 11.040 | +38.35% | +38.83% |
| ESPN gamecast | 15.890 | 21.860 | +37.57% | +38.64% |
| GitHub PR diff | 43.350 | 51.621 | +19.08% | +13.24% |

LTO off saved about two minutes per edited build but materially slowed rendering;
retain full ThinLTO. Raw rounds, build metadata, binary hashes and the comparison
are retained under the 8-CPU build's `report/control` directory in the private
bucket. The speculative LTO-off image build was cancelled after this result;
no LTO-off release profile or production deployment was applied.
