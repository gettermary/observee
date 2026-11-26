#!/usr/bin/env bash
# Checks every observee tool against a small test app on the real screen (macOS for now).
# It opens a window, clicks and types in it, then closes it. Don't use the mouse or keyboard
# while it runs. Tools that need a permission the terminal doesn't have are reported as skipped.
set -uo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cargo build --quiet --manifest-path "$root/Cargo.toml" || exit 1
swift build --quiet --package-path "$root/swift" --product ObserveeFixture || exit 1
observee="$root/target/debug/observee"
fixture="$(swift build --package-path "$root/swift" --show-bin-path)/ObserveeFixture"
app=ObserveeFixture

passed=0
failed=0
skipped=0
check() { # name, expected text, command...
  local name="$1" expected="$2"; shift 2
  local output
  output="$("$@" 2>&1)"
  if grep -qiF -- "$expected" <<<"$output"; then
    echo "✓ $name"
    passed=$((passed + 1))
  elif grep -qE "is off for|isn't supported" <<<"$output"; then
    echo "- $name (skipped: $(head -1 <<<"$output" | cut -c1-80))"
    skipped=$((skipped + 1))
  else
    echo "✗ $name: expected \"$expected\""
    sed 's/^/    /' <<<"$output" | head -15
    failed=$((failed + 1))
  fi
}
ref() { # pattern → the ref of the first read_ui line matching it
  "$observee" read_ui app=$app all=true | grep -E "^ *\[e[0-9]+\] .*$1" | head -1 | grep -oE 'e[0-9]+' | head -1
}

"$fixture" &
fixture_pid=$!
trap 'kill $fixture_pid 2>/dev/null' EXIT
sleep 2

check "open switches to the running app" "is now in front" "$observee" open app=$app
check "list_windows sees it" "$app" "$observee" list_windows
check "read_ui reads the heading" "Welcome to the observee fixture" "$observee" read_ui app=$app
check "read_ui lists the button" 'Button "Press me"' "$observee" read_ui app=$app
check "click by ref presses it" "Pressed [" "$observee" click ref="$(ref 'Button "Press me"')"
check "wait_for sees the change" "Found" "$observee" wait_for text="Pressed 1 time" app=$app timeout_ms=3000
check "click by text" 'Button "Press me"' "$observee" click text="Press me" app=$app
check "right click by ref uses the mouse" "Clicked [" "$observee" click ref="$(ref 'Text "Pressed 2 times"')" button=right
"$observee" press_key keys=escape app=$app >/dev/null
point="$("$observee" read_ui app=$app | grep 'Button "Press me"' | grep -oE '@\([0-9]+, [0-9]+' | tr -d '@(,')"
check "click by x, y names what it hit" 'on Button "Press me"' "$observee" click x="${point% *}" y="${point#* }"
check "three presses counted" "Pressed 3 times" "$observee" read_ui app=$app
check "type_text into a ref" "Typed 5 characters into" "$observee" type_text ref="$(ref 'TextField')" text=hello
check "the typing reached the app" "You typed: hello" "$observee" read_ui app=$app
check "press_key in the app" "Pressed mod+a delete" "$observee" press_key keys="mod+a delete" app=$app
check "wait_for gone" "is gone" "$observee" wait_for text="You typed: hello" gone=true app=$app timeout_ms=3000
check "click a checkbox by text" "Remember me" "$observee" click text="Remember me" app=$app
check "the checkbox is on" "[on]" bash -c "\"$observee\" read_ui app=$app | grep 'Remember me'"
check "scroll a ref" "Scrolled down" "$observee" scroll direction=down steps=10 ref="$(ref 'TextArea')"
check "move_mouse names what's under it" "over" "$observee" move_mouse x="${point% *}" y="${point#* }"
check "screenshot of the display" "Image:" "$observee" screenshot
check "screenshot of the app window" "$app window" "$observee" screenshot app=$app
check "find_text reads pixels" "observee fixture" "$observee" find_text text="observee fixture" app=$app
check "the action log recorded clicks" '"tool":"click"' tail -n 30 "$HOME/Library/Logs/observee/actions.jsonl"

echo
echo "$passed passed, $failed failed, $skipped skipped"
[[ $failed -eq 0 ]]
