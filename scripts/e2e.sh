#!/usr/bin/env bash
# Checks every observee tool against a small test app on the real screen (macOS for now).
#
# Part 1 works in the background, as observee does by default: the test app opens without taking
# focus, on the first display where its window can be seen (not behind a full-screen app), and the
# script checks that your front app and pointer never change. Part 2 uses the real mouse and
# keyboard (foreground=true), bringing the test app forward; --background-only skips it, e.g. while
# other agents are using the screen. Don't use the mouse or keyboard while it runs, so those checks
# are fair. Tools that need a permission the terminal doesn't have are reported as skipped.
set -uo pipefail
background_only=false
[[ "${1:-}" == "--background-only" ]] && background_only=true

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
where() { # pattern → "x=… y=… display=…" for the first read_ui line matching it
  "$observee" read_ui app=$app | grep -E "$1" | head -1 | grep -oE '@\([0-9]+, [0-9]+(, display [0-9]+)?' |
    sed -E 's/@\(([0-9]+), ([0-9]+)(, display ([0-9]+))?/x=\1 y=\2 display=\4/; s/display=$/display=1/'
}
front_app() { lsappinfo info -only name "$(lsappinfo front)" | cut -d'"' -f4; }
pointer() { osascript -l JavaScript -e 'ObjC.import("AppKit"); var p = $.NSEvent.mouseLocation; Math.round(p.x) + "," + Math.round(p.y)'; }

# The test app opens behind the app you're in, on a display where its window can be seen.
yours="$(front_app)"
fixture_pid=""
trap '[[ -n "$fixture_pid" ]] && kill $fixture_pid 2>/dev/null' EXIT
displays="$("$observee" list_windows | grep -cE '^  [0-9]+( \(main\))?: screenshot')"
for screen in $(seq 1 "$displays"); do
  "$fixture" --background --screen "$screen" &
  fixture_pid=$!
  sleep 1.5
  "$observee" list_windows | grep -q "$app" && break
  kill $fixture_pid
  fixture_pid=""
done
if [[ -z "$fixture_pid" ]]; then
  echo "The test window isn't visible on any display (each may be showing a full-screen app)."
  exit 1
fi
pointer_before="$(pointer)"

echo "Part 1: in the background, with $yours in front"
check "read_ui reads the heading" "Welcome to the observee fixture" "$observee" read_ui app=$app
check "read_ui lists the button" 'Button "Press me"' "$observee" read_ui app=$app
check "click by ref presses it" "Pressed [" "$observee" click ref="$(ref 'Button "Press me"')"
check "wait_for sees the change" "Found" "$observee" wait_for text="Pressed 1 time" app=$app timeout_ms=3000
check "click by text" 'Button "Press me"' "$observee" click text="Press me" app=$app
read -r -a point <<<"$(where 'Button "Press me"')"
check "click by x, y in the app's window" 'Button "Press me"' "$observee" click "${point[@]}" app=$app
check "three presses counted" "Pressed 3 times" "$observee" read_ui app=$app
check "click a label sends the click to the window" "in the background" "$observee" click ref="$(ref 'Text "Pressed 3 times"')"
check "type_text into a ref" "Typed 5 characters into" "$observee" type_text ref="$(ref 'TextField')" text=hello
check "the typing reached the app" "You typed: hello" "$observee" read_ui app=$app
check "select all and delete" "mod+a selected all the text" "$observee" press_key keys="mod+a delete" app=$app
check "the field is empty" 'TextField placeholder "Type here" @' bash -c "\"$observee\" read_ui app=$app | grep TextField"
check "wait_for gone" "is gone" "$observee" wait_for text="You typed: hello" gone=true app=$app timeout_ms=3000
check "type_text into the app's focused field" "Typed 3 characters" "$observee" type_text app=$app text=abc
check "that typing reached the app" "You typed: abc" "$observee" read_ui app=$app
check "click a checkbox by text" "Remember me" "$observee" click text="Remember me" app=$app
check "the checkbox is on" "[on]" bash -c "\"$observee\" read_ui app=$app | grep 'Remember me'"
check "the list starts at the top" "1 match" "$observee" find_text text="Line 1 of the" app=$app
check "scroll a ref" "in the background" "$observee" scroll direction=down steps=10 ref="$(ref 'TextArea')"
check "the list scrolled" "Didn't find" "$observee" find_text text="Line 1 of the" app=$app
check "right click opens the menu" "Opened the menu of" "$observee" click ref="$(ref 'TextField')" button=right
check "escape closes it" "Pressed escape" "$observee" press_key keys=escape app=$app
check "move_mouse hovers in the app" "the user's pointer didn't move" "$observee" move_mouse "${point[@]}" app=$app
read -r -a tap <<<"$(where 'Text "Taps: 0"')"
check "a click the app takes only in front is lost in the background" "in the background" "$observee" click "${tap[@]}" app=$app
check "so the tap area didn't count it" 'Text "Taps: 0"' "$observee" read_ui app=$app
check "bring_forward brings it forward for a moment" "came forward for a moment" "$observee" click "${tap[@]}" app=$app bring_forward=true
check "and the tap area counted it" 'Text "Taps: 1"' "$observee" read_ui app=$app
check "screenshot of the app window" "$app window" "$observee" screenshot app=$app
check "find_text reads pixels" "observee fixture" "$observee" find_text text="observee fixture" app=$app
check "your front app never changed" "$yours" front_app
check "your pointer never moved" "$pointer_before" pointer

if $background_only; then
  echo
  echo "$passed passed, $failed failed, $skipped skipped (part 2 skipped)"
  [[ $failed -eq 0 ]]
  exit
fi

echo
echo "Part 2: in the foreground, with the real mouse and keyboard"
check "open brings the app forward" "is now in front" "$observee" open app=$app foreground=true
check "right click by ref uses the mouse" "Clicked [" "$observee" click ref="$(ref 'Text "Pressed 3 times"')" button=right foreground=true
"$observee" press_key keys=escape app=$app foreground=true >/dev/null
check "click by x, y names what it hit" 'on Button "Press me"' "$observee" click "${point[@]}" foreground=true
check "four presses counted" "Pressed 4 times" "$observee" read_ui app=$app
check "type_text into a ref" "Typed 5 characters into" "$observee" type_text ref="$(ref 'TextField')" text=howdy foreground=true
check "the typing reached the app" "You typed: abchowdy" "$observee" read_ui app=$app
check "press_key in the app" "Pressed mod+a delete" "$observee" press_key keys="mod+a delete" app=$app foreground=true
check "wait_for gone" "is gone" "$observee" wait_for text="You typed: abchowdy" gone=true app=$app timeout_ms=3000
check "scroll a ref" "Scrolled up" "$observee" scroll direction=up steps=10 ref="$(ref 'TextArea')" foreground=true
check "move_mouse names what's under it" "over" "$observee" move_mouse "${point[@]}" foreground=true
check "screenshot of the display" "Image:" "$observee" screenshot
check "the action log recorded clicks" '"tool":"click"' tail -n 40 "$HOME/Library/Logs/observee/actions.jsonl"

echo
echo "$passed passed, $failed failed, $skipped skipped"
[[ $failed -eq 0 ]]
