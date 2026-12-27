#!/usr/bin/env bash
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

# Rehearse the production push and digest check without a GitHub package token.
set -euo pipefail
registry=$(docker run --detach --rm --publish 127.0.0.1::5000 \
  registry:3@sha256:b16f50434f3fc0f545c4b340b166b0d80f229c027859729bff1407396d006586)
trap 'docker rm --force "$registry"' EXIT
address=$(docker port "$registry" 5000/tcp)
[[ "$address" =~ ^127\.0\.0\.1:[0-9]+$ ]]
curl --retry 8 --retry-all-errors --retry-delay 1 --fail --silent --show-error "http://$address/v2/"
PYTHONPATH=deploy python3 - "$address" <<'PY'
import os
import sys
from marketing.release import push_verified_image

image = push_verified_image(os.environ["VERIFIED_IMAGE_ID"], sys.argv[1] + "/proa-marketing",
                            "test", os.environ.copy())
print("Verified", image)
PY
