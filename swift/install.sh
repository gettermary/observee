#!/usr/bin/env bash
# Builds observee and adds it to Claude Code for every project.
#
#   ./install.sh               # all tools
#   ./install.sh --read-only   # only the tools that look: screenshot, list_windows, read_ui
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd)"
swift build --package-path "$root" --configuration release --product observee
bin="$(swift build --package-path "$root" --configuration release --show-bin-path)/observee"

if command -v claude >/dev/null; then
  claude mcp remove observee --scope user >/dev/null 2>&1 || true
  claude mcp add observee --scope user -- "$bin" mcp "$@"
  echo "Added observee to Claude Code. Restart Claude Code to load it."
else
  echo "Built $bin. Claude Code isn't installed; add it to your MCP client as: $bin mcp $*"
fi

echo
"$bin" doctor || true
