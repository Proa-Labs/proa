#!/usr/bin/env bash
# Copyright Proa Labs, Inc.
# SPDX-License-Identifier: Apache-2.0

# One disposable, standard hosted VM per group. No external snapshot service.
set -euo pipefail
[[ "$RUNNER_ENVIRONMENT" == github-hosted && "$RUNNER_OS" == Linux ]]
[[ "$GITHUB_REPOSITORY" == Proa-Labs/proa && "$SUBJECT" == 7606f574968105276131a76f6206967a137ab2cd ]]
root="$RUNNER_TEMP/proa-measure"
data="$root/data"
archive="$RUNNER_TEMP/proa.tar.zst"
phase=$1
clock_ms() { date +%s%3N; }
started=$(clock_ms)
# The pool and its two loop devices only reference files created in this job.
# A read-only lower directory and a per-run upper directory are the fallback.
prepare() {
  mkdir "$root"
  mkdir "$data" "$root/seed" "$root/upper" "$root/work" "$root/empty"
  if command -v dmsetup >/dev/null && { sudo modprobe dm_thin_pool || sudo dmsetup targets | grep -q '^thin-pool'; }; then
    truncate -s 128M "$root/meta"
    truncate -s 32G "$root/blocks"
    meta=$(sudo losetup --find --show "$root/meta")
    blocks=$(sudo losetup --find --show "$root/blocks")
    sudo dmsetup create proabench-pool --table "0 67108864 thin-pool $meta $blocks 128 4096"
    echo dm-thin > "$root/backend"
  else
    echo overlay > "$root/backend"
  fi
  echo "STORAGE backend=$(cat "$root/backend")"
}
volume() {
  local id=$1
  if [[ "$backend" == dm-thin ]]; then
    if [[ $id == 2 ]]; then
      sudo dmsetup message proabench-pool 0 'create_snap 2 1'
    else
      sudo dmsetup message proabench-pool 0 "create_thin $id"
    fi
    sudo dmsetup create "proabench-$id" --table "0 50331648 thin /dev/mapper/proabench-pool $id"
    if [[ $id != 2 ]]; then
      sudo mkfs.ext4 -q -E nodiscard,lazy_itable_init=1 -m0 "/dev/mapper/proabench-$id"
    fi
    sudo mount -o noatime "/dev/mapper/proabench-$id" "$data"
    sudo chown "$(id -u):$(id -g)" "$data"
  elif [[ $id == 2 ]]; then
    sudo mount -t overlay overlay -o "lowerdir=$root/seed,upperdir=$root/upper,workdir=$root/work" "$data"
  elif [[ $id == 1 ]]; then
    sudo mount --bind "$root/seed" "$data"
  else
    sudo mount --bind "$root/empty" "$data"
  fi
  if [[ $id != 2 ]]; then
    mkdir "$data/proa" "$data/cargo"
    cp -a "$GITHUB_WORKSPACE/." "$data/proa/"
  fi
}
release_volume() {
  cd "$root"
  sudo umount "$data"
  if [[ "$backend" == dm-thin ]]; then
    sudo dmsetup remove --retry "proabench-$1"
  fi
}
if [[ "$phase" == prepare ]]; then
  prepare
  exit
fi
backend=$(cat "$root/backend")
export CARGO_HOME="$data/cargo"
case "$phase" in
  cold|receiver)
    volume 1
    test ! -e "$data/proa/target"
    test -z "$(ls -A "$CARGO_HOME")"
    if [[ "$phase" == receiver ]]; then exit; fi
    ;;
  fresh)
    test -s "$data/proa/target/.rust-ci-source-state.json"
    ;;
  seal)
    cd "$data/proa"
    git diff --quiet HEAD --
    git clean -qffdx -e /target/
    test "$(git rev-parse HEAD)" = "$SUBJECT"
    mkdir -p target "$CARGO_HOME/registry" "$CARGO_HOME/git"
    python3 scripts/rust_ci.py save-mtimes --state target/.rust-ci-source-state.json
    cd "$data"
    sync -f .
    sealed=$(clock_ms)
    tar --posix -I 'zstd -T0' -cf "$archive" proa/target cargo/registry cargo/git
    packed=$(clock_ms)
    echo "PARENT suite=$SUITE backend=$backend seal_ms=$((sealed-started)) pack_ms=$((packed-sealed)) bytes=$(stat -c %s "$archive")"
    du -sh proa/target cargo
    df -h "$root"
    exit
    ;;
  detach)
    release_volume 1
    exit
    ;;
  snapshot)
    volume 2
    ;;
  archive)
    # Both consumers start from the same producer. Neither reuses the other's writes.
    volume 3
    ;;
  *) exit 2 ;;
esac
cd "$data/proa"
if [[ "$phase" == archive || "$phase" == fresh ]]; then
  if [[ "$phase" == archive ]]; then tar -C "$data" -I zstd -xf "$archive"; fi
  python3 scripts/rust_ci.py restore-mtimes --state target/.rust-ci-source-state.json
fi
test "$(git rev-parse HEAD)" = "$SUBJECT"
git diff --quiet HEAD --
if [[ "$SUITE" == rust ]]; then
  # Regenerate sidecar readers after removing ignored per-package outputs.
  touch -c rsjs/tests/conformance_snapshots.rs rsjs_macros/tests/parser_counter.rs
fi
# Isolate scratch files, non-Cargo caches, and the runnable project outputs.
export RUNNER_TEMP="$root/scratch-$phase"
mkdir "$RUNNER_TEMP"
export XDG_CACHE_HOME="$RUNNER_TEMP/cache" UV_CACHE_DIR="$RUNNER_TEMP/uv" GOCACHE="$RUNNER_TEMP/go" GOMODCACHE="$RUNNER_TEMP/mod"
export GITHUB_WORKSPACE="$data/proa"
before=$(clock_ms)
echo "BEGIN suite=$SUITE phase=$phase backend=$backend sha=$SUBJECT restore_ms=$((before-started))"
status=0
bash "$root/../bench/commands.sh" || status=$?
after=$(clock_ms)
echo "RESULT suite=$SUITE phase=$phase backend=$backend restore_ms=$((before-started)) run_ms=$((after-before)) elapsed_ms=$((after-started)) exit=$status"
git diff --quiet HEAD --
if [[ "$phase" == snapshot ]]; then
  release_volume 2
  if [[ "$backend" == dm-thin ]]; then
    sudo dmsetup message proabench-pool 0 'delete 2'
    sudo dmsetup message proabench-pool 0 'delete 1'
  fi
fi
exit "$status"
