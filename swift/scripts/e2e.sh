#!/usr/bin/env bash
# Checks every observee tool against a small test app on the real screen.
# Needs Screen Recording and Accessibility for the terminal that runs it (see `observee doctor`).
# It opens a window, clicks and types in it, then closes it. Don't use the mouse while it runs.
set -uo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
swift build --package-path "$root" --product observee >/dev/null
swift build --package-path "$root" --product ObserveeFixture >/dev/null
bin="$(swift build --package-path "$root" --show-bin-path)"
observee="$bin/observee"

passed=0
failed=0
check() { # name, expected text, command...
  local name="$1" expected="$2"; shift 2
  local output
  output="$("$@" 2>&1)"
  if grep -qiF -- "$expected" <<<"$output"; then
    echo "✓ $name"
    passed=$((passed + 1))
  else
    echo "✗ $name: expected \"$expected\""
    sed 's/^/    /' <<<"$output" | head -15
    failed=$((failed + 1))
  fi
}

if ! "$observee" doctor >/dev/null 2>&1; then
  echo "Permissions are missing. Run: $observee doctor"
  exit 1
fi

"$bin/ObserveeFixture" &
fixture=$!
trap 'kill $fixture 2>/dev/null' EXIT
sleep 2
app="ObserveeFixture"

check "list_windows sees the fixture" "$app" "$observee" list_windows
check "read_ui reads the heading" "Welcome to the observee fixture" "$observee" read_ui app=$app
check "read_ui lists the button" 'Button "Press me"' "$observee" read_ui app=$app
button_ref="$("$observee" read_ui app=$app | grep -o '\[e[0-9]*\] Button "Press me"' | grep -o 'e[0-9]*')"
check "click by ref presses it" "Pressed [$button_ref]" "$observee" click ref="$button_ref"
check "the press changed the label" "Pressed 1 time" "$observee" read_ui app=$app
check "click by text finds it" 'Button "Press me"' "$observee" click text="Press me" app=$app
check "wait_for sees the new count" "Found" "$observee" wait_for text="Pressed 2 times" app=$app timeout_ms=3000
field_ref="$("$observee" read_ui app=$app | grep -o '\[e[0-9]*\] TextField' | head -1 | grep -o 'e[0-9]*')"
check "type_text into the field" "Typed 5 characters" "$observee" type_text ref="$field_ref" text=hello
check "the typing reached the app" "You typed: hello" "$observee" read_ui app=$app
check "press_key selects and deletes" "Pressed cmd+a delete" "$observee" press_key keys="cmd+a delete" app=$app
check "the field is empty again" "is gone" "$observee" wait_for text="You typed: hello" gone=true app=$app timeout_ms=3000
check "click toggles the checkbox" "Remember me" "$observee" click text="Remember me" app=$app
check "the checkbox is on" "[on]" bash -c "\"$observee\" read_ui app=$app | grep 'Remember me'"
check "screenshot of the display" "Image:" "$observee" screenshot
check "screenshot of the app window" "ObserveeFixture window" "$observee" screenshot app=$app
check "find_text reads pixels" "Welcome to the observee fixture" "$observee" find_text text="observee fixture" app=$app
line_ref="$("$observee" read_ui app=$app | grep -o '\[e[0-9]*\] TextArea' | head -1 | grep -o 'e[0-9]*')"
check "scroll the list" "Scrolled down" "$observee" scroll direction=down steps=10 ref="${line_ref:-e1}"
check "the log recorded actions" '"tool":"click"' tail -n 20 "$HOME/Library/Logs/observee/actions.jsonl"

echo
echo "$passed passed, $failed failed"
[[ $failed -eq 0 ]]
