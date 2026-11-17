#!/usr/bin/env bash
set -euo pipefail

TAG="${1:-}"
if [ -z "$TAG" ]; then
  VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n1)"
  if [ -z "$VERSION" ]; then
    echo "Failed to read workspace version from Cargo.toml" >&2
    exit 1
  fi
  TAG="v${VERSION}"
fi

if ! command -v git-cliff >/dev/null 2>&1; then
  echo "git-cliff is required to update CHANGELOG.md" >&2
  exit 1
fi

if git rev-parse -q --verify "refs/tags/${TAG}" >/dev/null; then
  git-cliff --config cliff.toml "${TAG}" --output CHANGELOG.md
else
  git-cliff --config cliff.toml --tag "${TAG}" --output CHANGELOG.md
fi
