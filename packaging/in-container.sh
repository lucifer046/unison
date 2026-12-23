#!/bin/bash
# Run a command in the build container (podman or docker), as the release workflow does.
# Build files go to target/container so they don't mix with yours.
set -euo pipefail
cd "$(dirname "$0")/.."
engine=$(command -v podman || command -v docker)
"$engine" build -q -t unison-audio-build -f packaging/Containerfile packaging >&2
mkdir -p target/container
exec "$engine" run --rm --security-opt label=disable -v "$PWD:/src" -w /src \
    -v unison-audio-cargo:/root/.cargo/registry \
    -e CARGO_TARGET_DIR=target/container -e CARGO_BUILD_JOBS unison-audio-build "$@"
