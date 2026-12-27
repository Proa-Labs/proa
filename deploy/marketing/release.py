#!/usr/bin/env python3
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

"""Publish a verified marketing image or deploy its immutable digest to Railway."""

import argparse
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile
import time
import urllib.error
import urllib.request


RUNTIME_REPOSITORY = "ghcr.io/proa-labs/proa-marketing"


def package_visibility(token):
    request = urllib.request.Request(
        "https://api.github.com/orgs/Proa-Labs/packages/container/proa-marketing",
        headers={"Authorization": f"Bearer {token}", "Accept": "application/vnd.github+json",
                 "User-Agent": "proa-release-ci/1"},
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return json.load(response)["visibility"]
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return None  # First push creates a private package by default.
        raise


def push_verified_image(image_id, repository, tag, environment):
    """Push by tested ID, then check what a consumer pulling by digest gets."""
    if not re.fullmatch(r"sha256:[0-9a-f]{64}", image_id):
        raise ValueError("Expected an immutable local image ID")
    destination = f"{repository}:{tag}"
    subprocess.run(["docker", "tag", image_id, destination], check=True, env=environment, timeout=30)
    subprocess.run(["docker", "push", destination], check=True, env=environment, timeout=600)
    manifest = json.loads(subprocess.check_output(
        ["docker", "buildx", "imagetools", "inspect", destination, "--format", "{{json .Manifest}}"],
        text=True, env=environment, timeout=60,
    ))
    digest = manifest.get("digest", "")
    if manifest.get("mediaType") not in (
        "application/vnd.oci.image.manifest.v1+json",
        "application/vnd.docker.distribution.manifest.v2+json",
    ) or not re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
        raise RuntimeError("Expected one runtime manifest with a valid digest")
    image = f"{repository}@{digest}"
    subprocess.run(["docker", "pull", image], check=True, env=environment, timeout=600)
    actual = subprocess.check_output(
        ["docker", "image", "inspect", "--format", "{{.Id}}", image],
        text=True, env=environment, timeout=30,
    ).strip()
    if actual != image_id:
        raise RuntimeError("Registry image differs from the image that passed smoke tests")
    return image


def publish_image():
    if (os.environ.get("GITHUB_EVENT_NAME") not in ("push", "workflow_dispatch")
            or os.environ.get("GITHUB_REF") != "refs/heads/main"):
        raise RuntimeError("Only a main branch build may publish a release")
    revision = os.environ["GITHUB_SHA"]
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ValueError("GITHUB_SHA must be a complete commit ID")
    tag = f"{revision}-{os.environ['GITHUB_RUN_ID']}-{os.environ['GITHUB_RUN_ATTEMPT']}"
    environment = os.environ.copy()
    token = environment.pop("GHCR_PUSH_TOKEN")
    if package_visibility(token) not in (None, "private"):
        raise RuntimeError("Refusing to publish to a non-private GHCR package")
    with tempfile.TemporaryDirectory(prefix="proa-release-auth-") as directory:
        environment["DOCKER_CONFIG"] = directory
        subprocess.run(
            ["docker", "login", "ghcr.io", "--username", os.environ["GHCR_USERNAME"], "--password-stdin"],
            input=token, text=True, check=True, env=environment, timeout=60,
        )
        image = push_verified_image(os.environ["VERIFIED_IMAGE_ID"], RUNTIME_REPOSITORY, tag, environment)
    if package_visibility(token) != "private":
        raise RuntimeError("GHCR runtime package must remain private")
    with open(os.environ["GITHUB_OUTPUT"], "a") as output:
        output.write(f"image={image}\n")
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as output:
        output.write(f"Verified release image `{image}` for commit `{revision}`.\n")


def api(query, variables):
    request = urllib.request.Request(
        "https://backboard.railway.app/graphql/v2",
        data=json.dumps({"query": query, "variables": variables}).encode(),
        headers={"Project-Access-Token": os.environ["RAILWAY_TOKEN"],
                 "Content-Type": "application/json", "User-Agent": "proa-release-ci/1"},
    )
    with urllib.request.urlopen(request, timeout=30) as response:
        result = json.load(response)
    if result.get("errors"):
        raise RuntimeError(result["errors"])
    return result["data"]


INSTANCE_QUERY = """query($service:String!,$environment:String!) {
    serviceInstance(serviceId:$service,environmentId:$environment) {
        source { image repo } railwayConfigFile
        healthcheckPath healthcheckTimeout restartPolicyType restartPolicyMaxRetries
        latestDeployment { id meta }
    }
}"""
UPDATE = """mutation($service:String!,$environment:String!,$input:ServiceInstanceUpdateInput!) {
    serviceInstanceUpdate(serviceId:$service,environmentId:$environment,input:$input)
}"""


def require_registry_credentials(variables):
    # Railway masks stored credentials. Never rotate them during cutover: a
    # failed staging operation could not restore the previous password.
    config = api("""query($environment:String!) {
        environment(id:$environment) { config(decryptVariables:false) }
    }""", variables)["environment"]["config"]
    credentials = (config.get("services", {}).get(variables["service"], {})
                   .get("deploy", {}).get("registryCredentials"))
    if not credentials or not credentials.get("username") or not credentials.get("password"):
        raise RuntimeError("Production cutover blocked: configure durable private-registry credentials in Railway first")
    if credentials["username"] == "oauth2accesstoken":
        raise RuntimeError("Production cutover blocked: expiring private-registry credentials are not supported")


def recover_deployment(image, variables, previous_id):
    """Reconcile an uncertain submission without repeating it or undoing it."""
    for attempt in range(12):
        if attempt:
            time.sleep(5)
        try:
            instance = api(INSTANCE_QUERY, variables)["serviceInstance"]
        except Exception:
            continue
        source = instance.get("source") or {}
        deployment = instance.get("latestDeployment") or {}
        if source.get("image") != image or source.get("repo"):
            break
        if (deployment.get("id") and deployment["id"] != previous_id
                and (deployment.get("meta") or {}).get("imageDigest") == image.split("@", 1)[1]):
            return deployment["id"]
    raise RuntimeError("Railway deployment request has an uncertain outcome; source was left untouched. "
                       "Inspect deployments and Git triggers before retrying cutover")


def stage_and_deploy(image, variables):
    previous = api(INSTANCE_QUERY, variables)["serviceInstance"]
    request_attempted = False
    try:
        api(UPDATE, variables | {"input": {
            "source": {"image": image, "repo": None}, "railwayConfigFile": None,
            "healthcheckPath": "/healthz", "healthcheckTimeout": 60,
            "restartPolicyType": "ON_FAILURE", "restartPolicyMaxRetries": 3,
        }})
        instance = api(INSTANCE_QUERY, variables)["serviceInstance"]
        if instance["source"]["image"] != image or instance["source"].get("repo"):
            raise RuntimeError("Railway did not apply the requested image source")
        previous_id = (instance.get("latestDeployment") or {}).get("id")
        # Mark uncertainty before the call: a timeout or signal cannot prove
        # that Railway rejected it. Never restore a source after this point.
        request_attempted = True
        try:
            return api("""mutation($service:String!,$environment:String!) {
                serviceInstanceDeployV2(serviceId:$service,environmentId:$environment)
            }""", variables)["serviceInstanceDeployV2"]
        except Exception:
            return recover_deployment(image, variables, previous_id)
    finally:
        if not request_attempted:
            # Handle API errors and SIGTERM between staging and requesting the
            # deployment. Never replace a source changed by another operator.
            current = api(INSTANCE_QUERY, variables)["serviceInstance"]
            if current.get("source") == {"image": image, "repo": None}:
                api(UPDATE, variables | {"input": {
                    "source": previous["source"] or {"image": None, "repo": None},
                    **{key: previous[key] for key in (
                        "railwayConfigFile", "healthcheckPath", "healthcheckTimeout",
                        "restartPolicyType", "restartPolicyMaxRetries",
                    )},
                }})


def verify_revision(url, revision, wait=60):
    """Poll `url` until it serves `revision`, for about `wait` seconds in all."""
    if not url.startswith("https://"):
        raise ValueError("Railway readiness verification requires an HTTPS URL")
    # Count time, not attempts: a site that hangs spends its whole request
    # timeout on every try, which would stretch a fixed number of tries to
    # three times the intended wait.
    deadline = time.monotonic() + wait
    last = None
    while True:
        try:
            # Cloudflare blocks urllib's default user agent on the public site.
            request = urllib.request.Request(url, headers={
                "Cache-Control": "no-cache", "User-Agent": "proa-release-ci/1",
            })
            timeout = min(10, max(1, deadline - time.monotonic()))
            with urllib.request.urlopen(request, timeout=timeout) as response:
                if response.status == 200 and response.headers.get("x-proa-revision") == revision:
                    return
                last = response.headers.get("x-proa-revision")
        except OSError as error:
            last = str(error)
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            break
        time.sleep(min(5, remaining))
    raise RuntimeError(f"Railway /readyz did not serve commit {revision}; last response: {last}")


def failure_reason(deployment):
    """Name the step Railway failed at; a bare status hides causes such as rejected registry credentials."""
    try:
        events = api("""query($id:String!) {
            deploymentEvents(id:$id,first:50) { edges { node { step payload { error } } } }
        }""", {"id": deployment})["deploymentEvents"]["edges"]
    except Exception:
        return ""  # The status is the failure; its explanation is best effort.
    errors = [f"{edge['node']['step']}: {edge['node']['payload']['error']}" for edge in events
              if (edge["node"].get("payload") or {}).get("error")]
    return "".join(f"\n  {error}" for error in errors)


def deploy(image, service, environment, revision, ready_url):
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ValueError("Deploy requires a complete source commit ID")
    if not ready_url.startswith("https://"):
        raise ValueError("Railway readiness verification requires an HTTPS URL")
    if not re.fullmatch(re.escape(RUNTIME_REPOSITORY) + r"@sha256:[0-9a-f]{64}", image):
        raise ValueError("Deploy requires a complete digest from the marketing release repository")
    variables = {"service": service, "environment": environment}
    require_registry_credentials(variables)
    # Image sources do not need GitHub build triggers. Remove only the
    # selected environment's main trigger, leaving PR environments intact.
    trigger_query = """query($project:String!,$service:String!,$environment:String!) {
        deploymentTriggers(projectId:$project,serviceId:$service,environmentId:$environment,first:100) {
            edges { node { id repository branch environmentId } }
        }
    }"""
    trigger_variables = variables | {"project": "36d8b540-8f29-4abf-befa-6f3f80646be7"}
    triggers = api(trigger_query, trigger_variables)["deploymentTriggers"]
    selected_triggers = [edge["node"] for edge in triggers["edges"]]
    for trigger in selected_triggers:
        if trigger["environmentId"] != environment or trigger["repository"] != "Proa-Labs/proa" or trigger["branch"] != "main":
            raise RuntimeError("Unexpected Railway trigger; refusing to remove it")
    deployment = stage_and_deploy(image, variables)
    # Remove triggers only once the deployment ID is known, including recovery
    # after a lost response. An uncertain submission never rolls back its source.
    remaining = api(trigger_query, trigger_variables)["deploymentTriggers"]
    remaining_ids = {edge["node"]["id"] for edge in remaining["edges"]}
    if not remaining_ids.issubset({trigger["id"] for trigger in selected_triggers}):
        raise RuntimeError("Railway triggers changed during cutover; refusing to remove them")
    for trigger_id in sorted(remaining_ids):
        api("mutation($id:String!){deploymentTriggerDelete(id:$id)}", {"id": trigger_id})
    started = time.monotonic()
    for _ in range(120):
        data = api("query($id:String!){deployment(id:$id){status meta}}", {"id": deployment})["deployment"]
        if data["status"] == "SUCCESS":
            if (data.get("meta") or {}).get("imageDigest") != image.split("@", 1)[1]:
                raise RuntimeError("Railway deployed a different image digest")
            verify_revision(ready_url, revision)
            return {"deployment": deployment, "image": image, "revision": revision, "seconds": round(time.monotonic() - started, 3)}
        if data["status"] in ("FAILED", "CRASHED", "REMOVED", "SKIPPED"):
            raise RuntimeError(f"Railway deployment {deployment}: {data['status']}{failure_reason(deployment)}")
        time.sleep(5)
    raise TimeoutError(f"Railway deployment {deployment} did not finish within ten minutes")


def deploy_image():
    result = deploy(os.environ["RELEASE_IMAGE"], os.environ["RAILWAY_SERVICE_ID"],
                    os.environ["RAILWAY_ENVIRONMENT_ID"], os.environ["GITHUB_SHA"],
                    os.environ["RAILWAY_READY_URL"])
    Path("railway-release.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result))
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as output:
            output.write(f"Railway deployed the verified release image in **{result['seconds']}s**.\n\nDeployment: `{result['deployment']}`\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("publish", "deploy", "verify-docs"))
    parser.add_argument("--revision", help="candidate commit to verify on the public docs site")
    args = parser.parse_args()

    def cancel(signum, _frame):
        raise SystemExit(128 + signum)

    signal.signal(signal.SIGTERM, cancel)
    signal.signal(signal.SIGINT, cancel)
    if args.command == "verify-docs":
        if not re.fullmatch(r"[0-9a-f]{40}", args.revision or ""):
            parser.error("verify-docs requires --revision with a full commit ID")
        # A release dispatched right after merge can overtake the deploy; give
        # main CI ten minutes to finish it before failing closed.
        verify_revision("https://proa.so/readyz", args.revision, wait=600)
    elif args.command == "publish":
        publish_image()
    else:
        deploy_image()


if __name__ == "__main__":
    main()
