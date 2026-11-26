#!/usr/bin/env bash
# Builds a macOS release on this Mac and publishes it as a GitHub Release, with no CI minutes.
#
#   scripts/release.sh            # build, tag v<Cargo.toml version>, push the tag, publish the release
#   scripts/release.sh --dry-run  # only build the files into dist/
#
# The binary is universal (Apple silicon and Intel) and signed ad hoc. The asset name has no version
# in it, so .../releases/latest/download/observee-macos-universal.tar.gz always gives the newest.
set -euo pipefail
dry_run=false
[[ "${1:-}" == "--dry-run" ]] && dry_run=true

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
command -v cargo >/dev/null || PATH="$HOME/.cargo/bin:$PATH"
version="$(sed -nE 's/^version = "([^"]+)"/\1/p' Cargo.toml | head -1)"
tag="v$version"

if ! $dry_run; then
  [[ -z "$(git status --porcelain)" ]] || { echo "Commit or stash your changes first."; exit 1; }
  if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
    echo "$tag already exists. Bump the version in Cargo.toml first."
    exit 1
  fi
fi

cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --quiet

targets=(aarch64-apple-darwin x86_64-apple-darwin)
rustup target add "${targets[@]}" >/dev/null
binaries=()
for target in "${targets[@]}"; do
  cargo build --release --target "$target"
  binaries+=("target/$target/release/observee")
done

rm -rf dist && mkdir dist
lipo -create -output dist/observee "${binaries[@]}"
codesign --force --sign - dist/observee
dist/observee --version

asset=observee-macos-universal.tar.gz
tar -czf "dist/$asset" -C dist observee
(cd dist && shasum -a 256 "$asset" >"$asset.sha256")
echo "Built dist/$asset ($(du -h "dist/$asset" | cut -f1))"
$dry_run && exit

git tag -a "$tag" -m "observee $version"
git push origin "$tag"
gh release create "$tag" "dist/$asset" "dist/$asset.sha256" --title "observee $version" --generate-notes \
  --notes "macOS, universal (Apple silicon and Intel). Install: download, then \`tar -xzf $asset\` and run \`./observee doctor\`. If you downloaded it in a browser, run \`xattr -d com.apple.quarantine observee\` first."
echo "Published $tag."
