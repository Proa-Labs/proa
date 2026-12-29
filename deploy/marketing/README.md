# Marketing releases

A GitHub-hosted Linux runner builds the site and tests it in Chromium. Only
`main` can publish to the private [GitHub Container Registry package](https://github.com/orgs/Proa-Labs/packages/container/package/proa-marketing).
Railway runs the tested image after CI passes. Railway preview environments
continue to use the source Dockerfile.

## What runs where

1. [CI](../../.github/workflows/ci.yml) runs the
   [image action](../../.github/actions/marketing-image/action.yml) on every
   push to `main`. A manual run on `main` also runs the full release pipeline.
   PRs that change the image or release pipeline rehearse it with read-only
   permissions and a disposable registry bound to the runner's loopback
   interface. Publication and deployment are separate main-only jobs.
2. [run-compiler.sh](run-compiler.sh) checks out the exact commit with
   `git archive`. The pinned Debian compiler container gets the source, a
   build directory and an output directory. [compile.sh](compile.sh) builds
   CSS, the locked CLI and the site with optimization level 3, 16 codegen units
   and ThinLTO. Both the compiler and runtime use Debian Bookworm.
   Download the `marketing-release-report-…` artifact from the run for
   the build log, Cargo timings and executable checksum. GitHub keeps
   reports for 14 days, including partial results from failed builds.
3. [verify-image.sh](verify-image.sh) packages those artifacts with the
   [site Dockerfile](../../proa_marketing/Dockerfile). The HTTP and Chromium
   checks run against the local image ID. They exercise the site, public
   assets, interactive pages, Node and Bun companions and the exact
   `x-proa-revision` on `/readyz`. The [accessibility checks](accessibility-smoke.mjs)
   run axe on five pages in light, dark and narrow views, including the
   panels revealed by the home page tabs and the search results. They also
   exercise keyboard navigation, returning focus after search and the menu
   at 200% text size. Review inconclusive results in the log manually.
   These checks run in the test container only.
4. [release.py](release.py) tags that image ID, pushes it and pulls the
   registry manifest by digest. The pulled image ID must match the tested
   one. The only deployment input is an immutable
   `ghcr.io/proa-labs/proa-marketing@sha256:…` reference.
5. The deployment job waits for both the release image and the required CI
   gate. It serializes production changes and rejects superseded commits.
   It verifies Railway's deployed digest and the public revision header.
   Search engine notification is best effort.

## Access and cache

- GitHub issues the main build a job token with `packages: write`. The
  publish step passes it to Docker, via standard input and a temporary
  configuration. Keep the package private and grant this repository access.
- Set the GitHub Actions secret `RAILWAY_PRODUCTION_TOKEN` to the scoped
  Railway project token. Only the deployment step receives it. Configure
  [private registry credentials](https://docs.railway.com/builds/private-registries)
  on the Railway production service with read access to the package.
  The deployment script checks for credentials and never rotates them.
- Only main restores and saves the pruned Cargo build from GitHub Actions
  cache. The compiler and toolchain determine cache compatibility. A cache
  miss or failed restore triggers a cold build. Oversized targets skip saving.
  Keep secrets out of every cache. PRs perform the release build cold.
- The complete GitHub-hosted runner list is checked by
  [workflow lint](../../scripts/check_workflow_runners.rb). No runner
  selector variables, external builder accounts or storage buckets are needed.

## Recovering a release

Open the failed step in [Actions](https://github.com/Proa-Labs/proa/actions/workflows/ci.yml).
A failure before deployment leaves the running site alone. A newer main
build can cancel an older build. If staging fails before submission, the
script restores the previous source and settings when safe. If a submission
times out, it looks for a matching Railway deployment without retrying the
mutation. When the outcome remains uncertain, inspect the production
deployment, source digest and Git trigger before rerunning anything.

Check the live revision with `curl -fsS -D - -o /dev/null https://proa.so/readyz`.
To retry a transient build failure, dispatch CI on the current `main`. To
roll back a code change, merge a revert through normal PR review and CI.
Both paths rebuild and retest the image.

## Measuring build performance

Run [Marketing build benchmark](../../.github/workflows/marketing-benchmark.yml)
manually. Choose `release` to measure the shipping profile, `compare` for
a same-runner runtime comparison, or `sweep` for all five build profiles.
Download the run's report artifact for build timings and runtime results.
Successful runs also keep the measured executables and their assets for
seven days. These measurements never publish an image or deploy a site.
[Prior measurements](../../scripts/perf/release_images/history.md) used
different machines and are historical context.
