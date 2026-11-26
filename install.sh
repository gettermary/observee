#!/usr/bin/env bash
# Builds observee and, if Claude Code is installed, adds it there for every project.
#
#   ./install.sh               # all tools
#   ./install.sh --read-only   # only the tools that look: screenshot, list_windows, read_ui, find_text, wait_for
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd)"
command -v cargo >/dev/null || PATH="$HOME/.cargo/bin:$PATH"
cargo build --release --manifest-path "$root/Cargo.toml"
bin="$root/target/release/observee"

if command -v claude >/dev/null; then
  claude mcp remove observee --scope user >/dev/null 2>&1 || true
  claude mcp add observee --scope user -- "$bin" mcp "$@"
  echo "Added observee to Claude Code. Restart Claude Code to load it."
else
  echo "Built $bin. Add it to your agent's MCP config as: $bin mcp $*"
fi

echo
"$bin" doctor || true
