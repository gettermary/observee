# observee

**Eyes and hands for AI agents on any computer.** With observee, Claude Code (or any MCP client) can
look at the screen, read any app's interface, click, type, and check that its change worked. That
includes native apps, not just the browser.

It's one small Rust binary with no runtime to install. See [DESIGN.md](DESIGN.md) for how it works
and the roadmap.

| Platform | Status |
|---|---|
| macOS | Works: every tool |
| Linux (X11, then Wayland) | In progress |
| Windows | In progress |
| Android, iOS Simulator | Planned |
| Remote machines | Works anywhere observee runs: `ssh host observee mcp` |

## Install

Requires Rust (`curl https://sh.rustup.rs -sSf | sh`).

```sh
git clone https://github.com/gettermary/observee && cd observee
./install.sh               # builds it and adds it to Claude Code for every project
```

Restart Claude Code, then ask something like *"look at my screen and tell me what's open"*.

### Permissions (macOS)

macOS gives these to **the app that runs Claude Code** (Terminal, iTerm, Ghostty, VS Code…), not to
observee itself:

| Permission | Needed for | Where |
|---|---|---|
| Accessibility | `read_ui`, `click`, `type_text`, `press_key`, `scroll`, `drag`, `move_mouse` | System Settings → Privacy & Security → Accessibility |
| Screen Recording | `screenshot`, `find_text`, window titles | System Settings → Privacy & Security → Screen & System Audio Recording |

Turn both on for your terminal, then quit and reopen it. `observee doctor` checks everything.

## Tools

| Tool | Does |
|---|---|
| `read_ui` | An app's interface as text: every button, field, link and piece of text, with refs like `[e12]` |
| `screenshot` | See a display (default), one app's window (`app`), or zoom into a `region` |
| `find_text` | Read text from pixels with on-device OCR, for apps `read_ui` can't read |
| `wait_for` | Wait until text appears or disappears, e.g. after a build or a page load |
| `list_windows` | Displays, the frontmost app, and visible windows with positions |
| `click` | Click a `ref` (pressed directly, so your mouse stays put), visible `text`, or an `x, y` |
| `type_text` | Type into a `ref` or an `app`; `submit` presses Return |
| `press_key` | Shortcuts in an `app`: `mod+t`, `enter`, `esc`, `mod+a delete` (`mod` is ⌘ on macOS, Ctrl elsewhere) |
| `scroll` | Up, down, left or right at a `ref` or point |
| `drag`, `move_mouse` | Drag between points, or hover |
| `open` | Switch to or open an app, or open a URL |

`read_ui` output looks like this. Refs go straight into `click`, `type_text` and `scroll`:

```
App: Safari (pid 812), window "GitHub" at (0, 33, 1512, 949)
Focused: [e7] TextField "Search or enter website name"
[e1] Button "Back" @(88, 52)
[e7] TextField "Search or enter website name" = "github.com" @(756, 52) [focused]
[e9] WebArea "GitHub" @(756, 500)
  [e10] Link "Pull requests" @(212, 140)
```

**Coordinates:** every x, y is a pixel in a full-display screenshot, so the agent clicks exactly
where it looked. Screenshots are at most 1568 pixels on the long side, which is what Claude sees
without resizing; `OBSERVEE_MAX_EDGE` changes that.

## Use from the shell

The same tools run without MCP. Images are saved, and their path is printed:

```sh
observee read_ui app=Safari
observee click ref=e10
observee type_text app=TextEdit text="hello" submit=true
observee press_key app=Safari keys="mod+l"
observee screenshot
```

## Safety

- **Keystrokes need a target:** `type_text` and `press_key` need an `app` or `ref`, so keys never
  land in whatever you happen to have in front. They're also never sent to the terminal running
  the agent, where they'd end up in its own prompt.
- **Covered targets:** when a click has to use the mouse and another app's window is in the way,
  the target's app is brought forward first, so the click doesn't go to the wrong app.
- **Blocked apps:** observee never reads, acts in or opens the apps in
  `~/.config/observee/config.json`, and blacks out their windows in screenshots. By default that's
  password managers and Keychain Access. `observee doctor` creates the file.
- **Read-only mode:** `./install.sh --read-only` (or `observee mcp --read-only`) offers only the
  tools that look.
- **Action log:** every action is written to `actions.jsonl` in the log folder
  (`~/Library/Logs/observee/` on macOS). Typed text is logged as a length only.
- **Approval:** Claude Code asks before each tool call unless you allow it. The looking tools are
  marked read-only, so you can allow those and keep approval for actions.
- **Password fields:** never read.
- **Untrusted text:** anything on screen can contain prompt injection, and the agent is told to
  treat it as data.

## Develop

```sh
cargo test               # unit tests against an in-memory fake platform; any OS, no permissions
cargo clippy --all-targets
scripts/e2e.sh           # every tool against a small test app on your real screen (macOS)
```

`scripts/e2e.sh` opens a test window, clicks and types in it, and closes it, so don't use the mouse
or keyboard while it runs. `swift/` holds the first, Swift-only macOS version. It's kept as a
reference until the Rust version has fully replaced it, and its test app is used by the e2e script.

Contributions are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers the workflow and what CI checks.

## License

[MIT](LICENSE). observee is made by the team behind [Termary](https://termary.com), a native macOS
terminal for running AI coding agents.
