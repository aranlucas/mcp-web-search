#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"

rust_checks() {
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked
}

# CI runs these on separate runners and requires Docker for the image job.
case "${1:-all}" in
    rust) rust_checks; exit ;;
    image) ;;
    all)
        if ! command -v docker >/dev/null || ! docker info >/dev/null; then
            echo "Skipping arm64 image build: Docker CLI missing or daemon unavailable" >&2
            rust_checks
            exit
        fi ;;
    *) echo "Usage: $0 [rust|image]" >&2; exit 2 ;;
esac

docker buildx build --platform linux/arm64 --provenance=false \
    --build-arg CARGO_BUILD_JOBS --output type=cacheonly . &
build=$!
trap 'kill "$build" 2>/dev/null || true; wait "$build" 2>/dev/null || true' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
if [[ ${1:-all} == all ]]; then
    rust_checks
fi
wait "$build"
trap - EXIT
