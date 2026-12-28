#!/usr/bin/env bash
# Cargo keeps every build it ever made. Once target/debug outgrows the limit (GB, 15 unless told), drops this
# workspace's builds and keeps its dependencies', which rarely change and take the longest to build.
set -euo pipefail

limit_gb="${1:-15}"
cd "$(dirname "$0")/.."

if [[ ! -d target/debug ]]; then
    echo "target/debug: nothing built"
    exit 0
fi

size_gb=$(($(du -sk target/debug | cut -f1) / 1024 / 1024))

if ((size_gb < limit_gb)); then
    echo "target/debug: ${size_gb} GB, under the limit of ${limit_gb} GB"
    exit 0
fi

echo "target/debug: ${size_gb} GB, over the limit of ${limit_gb} GB"
cargo clean --workspace --profile dev
