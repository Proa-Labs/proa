# GCP CI runners (ARC on GKE Standard)

Ephemeral, scale-to-zero GitHub Actions runners on spot pods. Scale-set names
are the `runs-on` labels: `CI_RUNNER` selects the trusted-main pool and the
workflow's literal `gcp-pr-ci` label selects the unprivileged pull-request pool.

| Piece | Where |
|---|---|
| Cluster | GKE Standard `proa-ci`, `us-west1-a`, project `airy-cycle-504821-k9` |
| Runner image | `us-west1-docker.pkg.dev/airy-cycle-504821-k9/ci-images/proa-runner` (build: `runner.Dockerfile`; v6 uses Actions runner 2.338.1 with patched Node 24.22.1) |
| Trusted scale set | helm release `gcp` / label `gcp-ci`, values: `runner-scale-set-values.yaml` |
| PR scale set | helm release `gcp-pr` / label `gcp-pr-ci`, values: `pr-runner-scale-set-values.yaml` |
| Controller | helm release `arc` in ns `arc-systems` (gha-runner-scale-set-controller 0.14.2) |
| Node pool | `runners-c4`: c4-standard-16-lssd **spot** across `us-west1-a,b,c`, one runner per node (see [2026-11-07](#2026-11-07-granite-rapids-runner-pool)); legacy `runners` (n2d-standard-8) kept for rollback |
| GitHub auth | k8s secret `proa-github-token` in `arc-runners` (rotate: recreate secret, restart listener) |
| sccache | bucket `gs://proa-ci-sccache` (30-day lifecycle), Workload Identity: KSA `arc-runners/runner` -> GSA `proa-ci-sccache@...` (objectAdmin); KSA `arc-runners/pr-runner` -> GSA `proa-ci-sccache-ro@...` (objectViewer only) |

The `gcp-ci` runner and its writable cache identity are trusted-main
infrastructure. Pull requests run on the separate `gcp-pr-ci` scale set,
because Rust build scripts execute repository code and must not be able to
poison cache objects later consumed by the `main` deployment job. The PR pool
uses the `pr-runner` Kubernetes service account, whose only GCP permission is
`roles/storage.objectViewer` on the sccache bucket, and `ci.yml` runs its
sccache in `READ_ONLY` mode: pull requests start from the cache that trusted
main runs populate but cannot write to it. Never bind `pr-runner` (or the
namespace default account) to the writable `proa-ci-sccache` GCP service
account. To recreate the read-only identity:

```text
gcloud iam service-accounts create proa-ci-sccache-ro --project airy-cycle-504821-k9
gcloud storage buckets add-iam-policy-binding gs://proa-ci-sccache \
  --member=serviceAccount:proa-ci-sccache-ro@airy-cycle-504821-k9.iam.gserviceaccount.com \
  --role=roles/storage.objectViewer
kubectl create serviceaccount pr-runner -n arc-runners
kubectl annotate serviceaccount pr-runner -n arc-runners \
  iam.gke.io/gcp-service-account=proa-ci-sccache-ro@airy-cycle-504821-k9.iam.gserviceaccount.com
gcloud iam service-accounts add-iam-policy-binding \
  proa-ci-sccache-ro@airy-cycle-504821-k9.iam.gserviceaccount.com \
  --role=roles/iam.workloadIdentityUser \
  --member="serviceAccount:airy-cycle-504821-k9.svc.id.goog[arc-runners/pr-runner]"
```

The trusted scale set registers at **organization scope** in the
`proa-trusted-main` runner group. GitHub restricts that group to repository
`Proa-Labs/proa` and this exact workflow reference:

```text
Proa-Labs/proa/.github/workflows/ci.yml@refs/heads/main
```

Keep `restricted_to_workflows` enabled and public repository access disabled.
Runner labels in a pull request are editable; the GitHub runner-group policy
is what prevents a PR from selecting the cache-writing runner. Do not register
`gcp-ci` at repository scope or move it to the default runner group. The PR
pool stays repository-scoped and has no trusted cache identity. Releases use
the unprivileged PR pool as well. Dispatch trusted CI only from `main`.

Before provisioning, confirm the runner group's repository and workflow
restrictions in organization Settings > Actions > Runner groups. Helm values
select an existing group; they do not create or enforce its access policy.
Changing a scale set's GitHub registration scope requires draining its jobs
and reinstalling that scale set. Leave the other scale sets running.

Rebuild image (`--tag` cannot select a non-root Dockerfile, hence the config):
  cd deploy/gcp-runners && gcloud builds submit --config cloudbuild.yaml --substitutions _TAG=<toolchain>-vN .
Then bump the tag in runner-scale-set-values.yaml and roll the fleet
(release `gcp` per `helm list -n arc-runners`; chart version matches `helm list`):
  helm upgrade gcp oci://ghcr.io/actions/actions-runner-controller-charts/gha-runner-scale-set --version 0.14.2 -n arc-runners -f runner-scale-set-values.yaml

Roll the isolated PR pool with the same chart version:
  helm upgrade --install gcp-pr oci://ghcr.io/actions/actions-runner-controller-charts/gha-runner-scale-set --version 0.14.2 -n arc-runners -f pr-runner-scale-set-values.yaml

For the October 2026 security update, build and publish `1.95.0-v6` before
applying these values. Changing `setup-node` only updates job commands; the
runner's separate `externals/node24/bin/node` executes JavaScript actions.
Runner 2.336.0 bundles Node 24.18.0; runner 2.338.1 bundles patched Node 24.22.1.
Inspect every organization scale set, including latency, benchmark, and
`proa-ui` pools maintained outside these two values files, and replace any
old runner tag or digest. Let active jobs finish, replace retained idle runners,
and verify `/home/runner/externals/node24/bin/node --version` on the replacement
image. Updating this repository alone does not roll the existing fleet.

The trusted repository runner variable is `CI_RUNNER=gcp-ci`. Keep the PR
label literal in `ci.yml`: this deliberately prevents a missing variable from
falling through to the trusted runner pool.

Any replacement trusted pool must use the same repository and workflow
restrictions before changing `CI_RUNNER`. Private fork PR workflows remain
disabled. If fork contributions are enabled later, require approval and keep
write tokens and secrets unavailable to fork workflows. Runners are single-use
JIT pods, but approved PRs still execute code inside this GCP project.

## Runner placement and cache transfers

CI's workflow lint, change detection, Windows cross-compilation check,
deployment tooling tests, aggregate gate, and Rust validation use standard
GitHub-hosted Linux. The aggregate check retains its required-check name.
Marketing linked tests, linked acceptance, and trusted release jobs use
self-hosted pools. `CI_RELEASE_RUNNER=gcp-release-ci` sends the Cloud Build
submit-and-wait job to the cheaper n2d Spot pool. This runner uses the same
trusted runner group and Workload Identity as `gcp-ci`. Unset
`CI_RELEASE_RUNNER` to return release builds to `CI_RUNNER`.

Install the release scale set before setting the variable:

```sh
helm upgrade --install gcp-release \
  oci://ghcr.io/actions/actions-runner-controller-charts/gha-runner-scale-set \
  --version 0.14.2 -n arc-runners \
  -f runner-scale-set-values.yaml -f release-runner-scale-set-values.yaml
```

Confirm the listener is ready in `arc-systems`. The release runner image
can follow its own update cadence because Cloud Build supplies the compiler.

Set the repository variable `CI_RUST_SELF_HOSTED=true` to return Rust validation
to the self-hosted pools. The PR runner then uses read-only GCS sccache, and
trusted main uses writable GCS sccache when `CI_RUNNER` is a GCP runner. Those
jobs can restore existing GitHub build archives, but skip GitHub archive
uploads. Whole-archive saves remain available on the GitHub cache backend.

The live C4 pool scales from zero to four nodes total across its three zones.
The cap is shared by all scale sets selecting C4. Excess jobs queue until a
slot opens.

## Quota notes (learned the hard way, 2026-08-07)

- `pd-balanced` (standard-rwo) counts against `SSD_TOTAL_GB`, same as
  pd-ssd. Every concurrent runner costs ~150GB of that quota: ~100GB
  Autopilot node boot disk + 50GB work volume.
- Granted us-west1 quotas: PREEMPTIBLE_CPUS=96, IN_USE_ADDRESSES=32
  (both auto-approved in minutes). SSD_TOTAL_GB request to 2000 is
  pending review; until granted, effective concurrency is ~1 runner.
- If a runner sits Pending through several autoscaler backoffs, ARC
  marks it Failed after 5 pod starts and stops retrying. Recycle with:
    kubectl delete ephemeralrunner --all -n arc-runners
  (the scale set immediately mints a fresh runner with a valid JIT token)

## 2026-11-07: Granite Rapids runner pool

The pull-request critical path, `Linked acceptance (pr)`, is three cargo-proa
shards that keep every CPU busy for the whole job, so it only gets faster with
more or faster cores. The same suite (`scripts/run_proa_cli_acceptance.sh pr`
at `03889a9`, same runner image and job environment, one pod per node) was
timed on each candidate before choosing:

| Node | CPU (all-core GHz) | pr-1 | pr-2 | pr-3 | Suite |
|---|---|---:|---:|---:|---:|
| n2d-standard-8 (previous pool) | AMD Milan 7B13 (2.8) | 781s | 366s | 562s | **811s** |
| c3d-standard-8 | AMD Genoa 9B14 (3.3) | 642s | 296s | 461s | 660s |
| c4-standard-8-lssd | Intel Granite Rapids 6985P-C (3.9) | 513s | 234s | 369s | 540s |
| c4-standard-16-lssd | Intel Granite Rapids 6985P-C (3.9) | 296s | 121s | 176s | **300s** |

Clock speed and core count both pay: the 16-vCPU Granite Rapids node runs
the suite in 5 minutes instead of 13.5. C4D (AMD Turin, 4.1 GHz boost) could
not be measured: `us-west1-a` is the only zone in the region that offers it
and it had no capacity for spot or on-demand VMs. Spot C4 was also exhausted
in `us-west1-a` at the time; the pool therefore spans all three zones with
the `ANY` location policy, and the cluster stays zonal (control plane in
`us-west1-a`; cross-zone traffic within the region is free).

Pool creation command with the current four-node ceiling:

```text
gcloud container node-pools create runners-c4 \
  --cluster proa-ci --zone us-west1-a --project airy-cycle-504821-k9 \
  --machine-type c4-standard-16-lssd --spot \
  --node-locations us-west1-a,us-west1-b,us-west1-c --location-policy=ANY \
  --image-type COS_CONTAINERD --num-nodes 0 \
  --enable-autoscaling --total-min-nodes 0 --total-max-nodes 4 \
  --workload-metadata=GKE_METADATA --metadata disable-legacy-endpoints=true \
  --disk-type hyperdisk-balanced --disk-size 75 \
  --ephemeral-storage-local-ssd count=2 \
  --node-labels ci-runner-pool=true,ci-runner-family=c4 \
  --node-taints ci-runner-pool=true:NoSchedule
```

Notes that matter when changing it:

- C4 only boots from Hyperdisk; `pd-standard` is rejected. The `-lssd`
  shapes have a fixed local SSD count (1 for 8 vCPU, 2 for 16 vCPU) and
  `--ephemeral-storage-local-ssd count=` must match it.
- One runner per node: both values files request 15 CPU and 48Gi. An 8-vCPU
  C4 node (30 GB) leaves only about 25.7 GiB allocatable, so the previous
  26Gi request would never schedule there.
- `--total-max-nodes` caps the entire multi-zone pool. The four-node cap
  allows 64 C4 vCPUs within the 96-vCPU Spot quota in `us-west1`. Main pushes
  can request more runners than the cap, so excess jobs queue.
- Both scale sets select the pool with `ci-runner-family: c4`. The legacy
  `runners` pool (n2d-standard-8) is labeled `ci-runner-family=n2d` and keeps
  the `ci-runner-pool` label and taint. To roll back a scale set, change
  `ci-runner-family` to `"n2d"` **and** restore the requests that fit an
  8-vCPU node, `cpu: "7"` and `memory: "26Gi"` (a 15 CPU / 48Gi runner never
  schedules there), then run the `helm upgrade` for that release. Merely
  deleting the selector line leaves both pools eligible with requests only
  the C4 pool can satisfy. The other repositories' scale sets on this cluster
  (`gcp-latency-*`, `gcp-proa-benchmarks-*`, `gcp-proa-ui-*`) still select
  only `ci-runner-pool: "true"` with 7 CPU / 26Gi requests, so the
  autoscaler may place them on either pool. Move them to `ci-runner-family`
  before deleting the legacy pool.
- Spot prices (us-west1, 2026-11): n2d-standard-8 about $0.17/h,
  c4-standard-16-lssd about $0.57/h including the two local SSDs. A job that
  takes 2.7x less time on a 3.3x pricier node costs roughly a quarter more,
  about five cents for the linked acceptance job.

## 2026-08-08: rebuilt as GKE Standard (Autopilot retired)

Autopilot's fixed 100GB pd-ssd boot disk per node consumed the entire
500GB SSD_TOTAL_GB quota (system nodes included), stalling every
scale-up behind a quota review. Standard mode removes the wall:

- Cluster `proa-ci`, **zonal us-west1-a**, image streaming on, WI pool
  unchanged. Default pool: 1x e2-medium (system pods, pd-standard).
- Runner pool `runners`: n2d-standard-8 **spot**, autoscale 0-8,
  75GB pd-standard boot, **1x local NVMe** via
  `--ephemeral-storage-local-ssd`; labeled+tainted `ci-runner-pool=true`.
- Runner pods: no PVC at all. `_work` is an emptyDir landing on the
  NVMe (80Gi ephemeral-storage request), so storage draws zero
  PD quota and is faster than pd-ssd.
- Quota per concurrent runner is now just 8 spot CPUs (96 granted =
  12 concurrent) and 75GB of the 4TB pd-standard pool.

Expected latency: first job of a session ~2-3 min (spot VM boot);
warm-node jobs start in seconds. To pin latency near zero, set
minRunners: 1 (~$50/mo for one always-on spot runner).

## 2026-08-08 postmortem: why jobs were never delivered

Three stacked faults, in causal order:
1. **Stale runner binary (root cause).** The runner image pinned
   `actions-runner:2.321.0` (2024). It connected and registered but could
   not complete the current broker handshake: REST showed the runner
   `offline`, it received no work, and exited cleanly. Symptom at every
   other layer looked like "runner up, job queued forever". Keep the
   image's base current; a runner more than a few releases behind is
   silently refused work.
2. **ARC 0.9.3 chart** predated the ghalistener protocol; upgrade in
   place poisoned the controller cache (CRD schema change on
   EphemeralRunnerStatus.failures). helm does not upgrade CRDs: a chart
   major bump needs uninstall + CRD delete (strip finalizers) + fresh
   install.
3. **Scale-set name reuse** after uninstall-while-jobs-queued leaves
   orphaned assignments; the fleet label is now `gcp-ci` and CI_RUNNER
   points at it.


## Marketing release images

`ci.yml` builds the marketing release image in parallel with validation, then
copies the checked runtime image to private GHCR and passes its immutable digest
to Railway only after the CI gate succeeds. The copy must preserve the exact
digest checked by Cloud Build. Package visibility is checked before and after
publishing; a public package or a changed digest stops the release.
The `release-image` and `deploy-release` jobs run only on trusted `main` events.
PR jobs cannot access the release builder, its cache, or the Railway credential.

The release entry point is `deploy/marketing/release.py`: CI calls it with
`build` to submit and await Cloud Build, or `deploy` to cut over Railway. The
compilation and packaging commands live directly in `cloudbuild.yaml`.
Experimental profiling tools live separately in `scripts/perf/release_images/`;
the release workflow does not invoke them.

The runner has no Docker daemon. It submits `deploy/marketing/cloudbuild.yaml`
to native x86-64 Cloud Build workers. The build retains the existing linked Proa
pipeline and produces the same binary, static assets, and Node/Bun companions.
`BUILD_ARTIFACTS=prebuilt` skips the Rust Docker stage during packaging. Image
checks exercise HTTP routes, asset delivery, companions, and browser hydration
before the image is published. Compiler caches and tool images stay in private
GCP storage; only the checked runtime image is copied to
`ghcr.io/proa-labs/proa-marketing`. The trusted release job uses its short-lived
`GITHUB_TOKEN` with `packages: write` for that copy. PR jobs have no package-write
permission. The registry copy tool is pinned by version and archive SHA-256.

Run `bash deploy/marketing/setup-gcp.sh` once with project administrator access.
It creates a private release repository and separates compiler-cache writes,
image writes, and image pulls across scoped identities. The existing trusted
runner identity may submit builds as the release builder and mint short-lived
registry read tokens as the scoped pull identity for validation. Those expiring
tokens must not be persisted as Railway production pull credentials. Configure a
**production-scoped** Railway project token in the repository secret
`RAILWAY_PRODUCTION_TOKEN`. The runner also needs bucket-scoped
`storage.buckets.get` (Legacy Bucket Reader) and project Service Usage Consumer
access for `gcloud builds submit`; the setup script grants both.
Private registry credentials require Railway Pro; the workspace was upgraded
with the owner's consent during validation.
The first CI cutover changes production to the image source and removes only
its GitHub build trigger. The deployment must then pass Railway's health check
before the job succeeds. Preview environments retain their source configuration.

**Initial cutover prerequisite:** configure durable GHCR pull credentials on the
production Railway service. Use a classic GitHub personal access token with
`read:packages` and access to the private `proa-marketing` package. Keep it out of
source files and build logs. Railway's [private registry guide](https://docs.railway.com/builds/private-registries)
describes its GHCR token field. This GCP organization blocks service-account keys;
expiring Artifact Registry access tokens cannot support later restarts or
redeployments. The GHCR mirror removes that dependency.

The deployment script checks for registry credentials before staging a source.
The release workflow never writes or rotates them: Railway masks stored
passwords, so the script cannot save the old password for rollback. This keeps a
failed credential rotation from breaking pulls of the previous image. Credential
rotation is a separate operator action. The presence check cannot establish
whether masked credentials are valid or durable.

Manual `workflow_dispatch` currently repeats the complete native compilation,
image packaging, HTTP and Playwright checks, and normal CI gate before deploying.
It is **not** a credential-only refresh or a fast rollback. Reverting on `main`
and dispatching runs that same full pipeline. There
is currently no supported production image deployment path until durable pull
credentials are configured; dispatch cannot bypass this blocker.

The image packages the full Git commit in `PROA_BUILD_REVISION`; image smoke
checks and the final public `/readyz` probe must return that exact revision in
`x-proa-revision`, in addition to Railway's digest check.

Main CI runs independently. A newer release-image job cancels the older build;
the SIGTERM/SIGINT handler cancels its Cloud Build. Only the Railway cutover job
serializes, without automatic cancellation. Its current-main check rejects a
superseded revision after it acquires the production concurrency group.
If a staging API call fails or the job receives SIGTERM/SIGINT before attempting
deployment, the script restores the previous source, config-file selection,
healthcheck and restart settings while leaving a source changed by another
operator alone. Registry credentials remain unchanged throughout.

If the deployment request loses its response, the script polls the service
repeatedly for a new deployment with the requested image digest. A match
continues through Git trigger removal, deployment status and public revision
verification without submitting another deployment. If the outcome remains
unknown, or the process receives a signal during submission, the source stays
untouched and the job fails. Inspect Railway's deployments and production Git
triggers before retrying: absence from a timed-out query does not prove the
request was rejected. Never restore the old source while a new deployment might
still be running. Trigger deletion happens only after a deployment ID is known.
SIGKILL, runner loss, and an unavailable Railway API can also prevent cleanup;
inspect the same state before any dashboard deployment or CI retry.

The cache archive includes the content-stable source tree, Cargo registry, CLI,
descriptor artifacts, and final artifacts. It is restored into the same paths
on fresh workers; this preserves Cargo's timestamp and Proa's identity checks.
Restore streams from GCS through zstd and tar. An interrupted download retries
the same object generation up to twice. Each attempt unpacks in a fresh directory
on the cache volume. Save streams to a per-build object
and promotes it only after tar, compression and upload all succeed. Promotion
uses the generation observed at restore; a competing publisher leaves its
completed cache intact. The staging object is removed on normal exit or failure.
No multi-GB archive is staged on worker disk. Save runs alongside image packaging
and smoke tests; compilation stages the runtime artifacts before either starts.
The pinned compile-tools, Node and Playwright images prefetch while cache
restore starts. A pinned BuildKit container also starts then. Packaging waits
for compilation and this preparation; compilation only waits for cache restore.
A missing archive starts a cold build. Never share this bucket or identity with
PR runners. To invalidate incompatible caches, change `_CACHE` in the build
configuration. The cloud build is cancelled when its CI job receives SIGTERM or
polling exits without a terminal result; transient polling errors get three
attempts before cancellation.

Runtime image layers put Node, Bun and companions before the application files.
Assets remain root-owned and readable by the non-root service user; there is no
recursive ownership layer. The commit revision is applied last so it cannot
invalidate dependency installation. Packaging uses BuildKit's docker-container
builder and a separate private registry cache, with `mode=max` so intermediate
companions and runtime dependency layers survive between workers. `--load`
keeps the runtime image on the worker for HTTP and browser tests; Cloud Build's
final `images:` publication still happens only after every step succeeds.
The registry cache can be exported before smoke tests complete and is never a
deployable release reference. Only trusted builds may write either cache.
Pulling runtime bases into the Docker daemon would not warm BuildKit's separate
content store; the registry cache supplies those layers instead.
The Railway job does not install gcloud.

Two private, digest-pinned tools images replace per-release package installation.
The compile image Dockerfile installs the pinned workspace Rust toolchain and Clippy/rustfmt,
build-essential, OpenSSL headers, Python, time, zstd, and checksum-verified
Tailwind 3.4.18. The cache/package image extends the minimal Cloud SDK `stable`
image with OS CA certificates, zstd, Docker CLI, and buildx 0.29.1, which supports the worker's
Docker API 1.41. Each buildx invocation selects the daemon's reported API
version; its credentials and state use a separate Docker config directory.
Cloud SDK `slim` contains more packages
than `stable` and would increase the download. Neither tools image ships in the
application runtime.

When changing the toolchain or these tools, rebuild them explicitly:

```sh
gcloud builds submit . --async --config=deploy/marketing/tools.yaml \
  --project=airy-cycle-504821-k9 \
  --service-account=projects/airy-cycle-504821-k9/serviceAccounts/proa-marketing-builder@airy-cycle-504821-k9.iam.gserviceaccount.com \
  --gcs-source-staging-dir=gs://airy-cycle-504821-k9-marketing-cache/sources \
  --substitutions=_TAG=YOUR_UNIQUE_TOOLS_VERSION
```

Read the completed build's `results.images` digests, then update `_COMPILE_TOOLS`
and `_CACHE_TOOLS` in both release and benchmark configurations. Tags are only
maintenance build outputs; releases always consume immutable digests. The tools
build is not part of a normal release.

To reproduce compilation and runtime measurements:

```sh
gcloud builds submit . --async --config=scripts/perf/release_images/benchmark.yaml \
  --project=airy-cycle-504821-k9 \
  --service-account=projects/airy-cycle-504821-k9/serviceAccounts/proa-marketing-builder@airy-cycle-504821-k9.iam.gserviceaccount.com \
  --gcs-source-staging-dir=gs://airy-cycle-504821-k9-marketing-cache/sources \
  --substitutions='_VARIANTS=16:thin 16:off,_EXTRA_ARGS=--compare-runtime'
```

This runs cold, unchanged, and one-link-change builds for each selected codegen/LTO
configuration, with the application always at optimization level 3. Reports
include elapsed time, peak RSS and CPU, Cargo timing HTML, fingerprint logs,
binary sizes/checksums, and 1,000 SSR samples per showcase page. This PR keeps
main's descriptor policy 4, including its inherited profile
optimization level. The optimization-level-0 descriptor change is deferred
until after #13's descriptor policy 7; it is not active on this branch. Final
compilation retains optimization level 3, CGU16 and full ThinLTO. The CLI itself
uses `release-fast` because
its own executable is a build tool rather than a published render benchmark.
Reports are stored under the build ID in the private marketing cache bucket.
CPU time and peak RSS describe each timed build stage; descriptor and final
elapsed times come from Cargo's completion lines.
Successful benchmark builds also retain their binaries and packaged assets for
controlled runtime comparisons. Record worker CPU models alongside timings:
native Cloud Build workers of the same machine class can still vary. The example
also alternates the two retained binaries over three SSR rounds on that worker,
reporting median and p95 render times. Omit `--substitutions` for the full default profile sweep. Add `--machine-type=e2-highcpu-32` to compare the same source and
profiles on a larger worker; keep those results separate from the 8-CPU run.

Download reports and compare complete results with:

```sh
python3 scripts/perf/release_images/report.py path/to/cgu1-thin path/to/cgu16-thin
```

Compare retained binaries on the same native Linux worker before selecting a
runtime profile. The comparison alternates execution order over three rounds,
with 100 warmups and 1,000 timed SSR samples per page in each round:

```sh
chmod +x artifacts/cgu1-thin/proa_marketing artifacts/cgu16-thin/proa_marketing
python3 scripts/perf/release_images/runtime_compare.py \
  artifacts/cgu1-thin/proa_marketing artifacts/cgu16-thin/proa_marketing \
  artifacts/cgu16-thin runtime-comparison
```

### Native measurements, 2026-10-15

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

### Native overhead validation, 2026-10-17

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
