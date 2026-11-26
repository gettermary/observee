# observee

**Eyes and hands for AI agents on any computer.** With observee, your AI agent (Claude Code, Codex,
Cursor, or anything else that speaks MCP) can look at the screen, read any app's interface, click,
type, and check that its change worked. That includes native apps, not just the browser.

It's one small Rust binary with no runtime to install. See [DESIGN.md](DESIGN.md) for how it works
and the roadmap.

| Platform | Status |
|---|---|
| macOS | Works: every tool |
| Linux (X11, then Wayland) | Next: not started yet |
| Windows | Planned |
| Android, iOS Simulator | Planned |
| Remote machines | Works anywhere observee runs: `ssh host observee mcp` |

## Install

Download the latest release (macOS, Apple silicon and Intel):

```sh
mkdir -p ~/.local/bin
curl -fsSL https://github.com/gettermary/observee/releases/latest/download/observee-macos-universal.tar.gz | tar -xz -C ~/.local/bin
```

Then add it to your agent:

| Agent | Command |
|---|---|
| Claude Code | `claude mcp add observee --scope user -- ~/.local/bin/observee mcp` |
| Codex | `codex mcp add observee -- ~/.local/bin/observee mcp` |
| Gemini CLI | `gemini mcp add --scope user observee ~/.local/bin/observee mcp` |

Anything else that speaks MCP (Cursor, Claude Desktop, Windsurf…) takes the usual config entry. Use
the full path, since `~` isn't expanded there:

```json
{ "mcpServers": { "observee": { "command": "/Users/you/.local/bin/observee", "args": ["mcp"] } } }
```

Or build it from source, which needs Rust (`curl https://sh.rustup.rs -sSf | sh`):

```sh
git clone https://github.com/gettermary/observee && cd observee
./install.sh               # builds it, and adds it to Claude Code if that's installed
```

Restart your agent, then ask something like *"look at my screen and tell me what's open"*.

### Permissions (macOS)

macOS gives these to **the app that runs your agent** (Terminal, iTerm, Ghostty, VS Code, Cursor…),
not to observee itself:

| Permission | Needed for | Where |
|---|---|---|
| Accessibility | `read_ui`, `click`, `type_text`, `press_key`, `scroll`, `drag`, `move_mouse` | System Settings → Privacy & Security → Accessibility |
| Screen Recording | `screenshot`, `find_text`, window titles | System Settings → Privacy & Security → Screen & System Audio Recording |

Turn both on for that app, then quit and reopen it. `observee doctor` checks everything.

## Works in the background

You keep your mouse and keyboard. observee acts in the app the agent names without bringing it
forward or moving your pointer, so you can keep working in another app while the agent works in
its own.

| Action | How it reaches a background app |
|---|---|
| Click | Buttons, links, checkboxes and clickable parts of web pages are pressed through the accessibility API. Other spots in native apps get mouse events sent to that window only. |
| Type | Keys go straight to the app when the target field has its focus; otherwise the text goes into the field directly. Either way the field is checked afterwards. |
| Shortcuts | `mod+a`, `mod+s` and the like choose the app's menu item for them. Other keys go to the app. |
| Scroll | Native apps get scroll events sent to that window. Web pages scroll an element into view. |
| Look | `read_ui` reads any app, and `screenshot app=…` captures its window even behind others. |

**The sign:** while observee works, a purple outline with a small "observee · clicking" label
surrounds the window it's acting in. Clicks pass through it and it fades a few seconds after the
last action. It's never in screenshots.

**Apps that only listen in front:** some apps ignore clicks on a background window: iPhone
Mirroring, and web pages where a field is clicked or nothing can be pressed. For those, observee
brings the app forward for a moment, sends the click or keys to its window, and puts your app back,
still without touching your pointer. Anything you type in that moment is held and then delivered to
your app, so nothing is lost or typed into the wrong place. iPhone Mirroring's clicks always work this way
(its keys reach it in the background); add other apps to `"frontApps"` in
`~/.config/observee/config.json`, and the agent can ask for it on any action with
`bring_forward: true`.

**The real mouse:** only with `foreground: true`, for things that truly need the pointer: drags
between apps, hover effects, games. A window on another Space (for example behind a full-screen
app) can't be read at all, so keep the apps the agent uses on a display you can see. To always use
the real mouse and keyboard, set `"background": false`; `"showActivity": false` turns the sign
off.

## Tools

| Tool | Does |
|---|---|
| `read_ui` | An app's interface as text: every button, field, link and piece of text, with refs like `[e12]` |
| `screenshot` | See a display (default), one app's window (`app`), or zoom into a `region` |
| `find_text` | Read text from pixels with on-device OCR, for apps `read_ui` can't read |
| `wait_for` | Wait until text appears or disappears, e.g. after a build or a page load |
| `list_windows` | Displays, the frontmost app, and visible windows with positions |
| `click` | Click a `ref`, visible `text`, or an `x, y` |
| `type_text` | Type into a `ref` or an `app`; `submit` presses Return |
| `press_key` | Shortcuts in an `app`: `mod+t`, `enter`, `esc`, `mod+a delete` (`mod` is ⌘ on macOS, Ctrl elsewhere) |
| `scroll` | Up, down, left or right at a `ref` or point |
| `drag`, `move_mouse` | Drag between points, or hover |
| `open` | Open an app or a URL, behind your windows |

Every action works in the background; `bring_forward: true` brings the app forward for a moment
without the pointer, and `foreground: true` uses the real mouse and keyboard.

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

- **Keystrokes need a target:** `type_text` and `press_key` need an `app` or `ref`. In the
  background, keys go only to that app; in the foreground they'd land in whatever is in front, so
  the app is brought forward first. They're never sent to the terminal running the agent, where
  they'd end up in its own prompt.
- **Covered targets:** in the background a click reaches the target's own window even when another
  covers it. In the foreground, the target's app is brought forward first, so the click doesn't go
  to the wrong app.
- **Blocked apps:** observee never reads, acts in or opens the apps in
  `~/.config/observee/config.json`, and blacks out their windows in screenshots. By default that's
  password managers and Keychain Access. `observee doctor` creates the file.
- **Read-only mode:** `./install.sh --read-only` (or `observee mcp --read-only`) offers only the
  tools that look.
- **Action log:** every action is written to `actions.jsonl` in the log folder
  (`~/Library/Logs/observee/` on macOS). Typed text is logged as a length only.
- **Approval:** agents like Claude Code and Codex ask before each tool call unless you allow it.
  The looking tools are marked read-only, so you can allow those and keep approval for actions.
- **Password fields:** never read.
- **Untrusted text:** anything on screen can contain prompt injection, and the agent is told to
  treat it as data.

## Develop

```sh
cargo test               # unit tests against an in-memory fake platform; any OS, no permissions
cargo clippy --all-targets
scripts/e2e.sh           # every tool against a small test app on your real screen (macOS)
```

`scripts/e2e.sh` opens a test window behind the app you're in, works in it in the background
(checking that your front app and pointer never change), then again in the foreground, and closes
it. Don't use the mouse or keyboard while it runs. `swift/` holds the first, Swift-only macOS version. It's kept as a
reference until the Rust version has fully replaced it, and its test app is used by the e2e script.

Contributions are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers the workflow and what CI checks.

## License

[MIT](LICENSE). observee is made by the team behind [Termary](https://termary.com), a native macOS
terminal for running AI coding agents.
