# observee: design

observee gives an AI agent **eyes and hands on any computer**. Through it, an agent can look at the
screen, read any app's interface, click, type, and check that its change worked. It runs on macOS,
Linux, Windows, phones (Android, iOS Simulator) and remote or headless machines.

It's built **for Claude Code first**: an MCP server over stdio that Claude Code starts on its own.
Any other MCP client works too, and every tool also runs from the shell. It's one Rust binary per OS
with no runtime to install, and it will be open source (MIT).

## 1. Goals

- **Any device:** the same tools, output and coordinates on every OS, so the agent doesn't have to
  learn each platform.
- **Agent-first:** made for a model reading the results, not a person. Text before pixels, exact refs
  instead of guessed coordinates, few tokens, and every result says what happened. Every error says
  what to do next.
- **Check, not just act:** `wait_for`, `find_text` and screenshots let the agent confirm its change
  worked.
- **Out of the user's way:** actions reach the target app in the background, without bringing it
  forward or moving the pointer, so the user keeps using the computer while the agent works. An
  outline shows where the agent is working.
- **Safe by default:** read-only mode, blocked apps, never typing into the agent's own terminal, and
  an action log.
- **Easy to set up:** one command to install, and `observee doctor` explains anything missing.

Not goals: getting around OS permission prompts, recording video, or acting as an agent itself.
observee is the agent's tools, not a second agent.

## 2. Existing projects, and why build another

| Project | What it is | Gap |
|---|---|---|
| Playwright MCP, Chrome DevTools MCP | Agents drive a browser | Only the browser |
| Anthropic computer-use demo | Claude controls a Linux desktop in Docker | One Linux VM, pixels only |
| Open Interpreter, UI-TARS Desktop | Full agents with their own model loop | They replace Claude Code instead of giving it eyes |
| Peekaboo | macOS screenshots and GUI automation over MCP | The closest project. macOS only; check its current features before launch |

**What observee adds:**
- **Every OS:** one tool set across macOS, Linux, Windows and phones.
- **Playwright-style refs for native apps:** `read_ui` returns `[e12] Button "Save"`, and the agent
  calls `click ref=e12`.
- **OCR fallback** for anything without accessibility.
- **A single binary**, with the safety rules built in.

## 3. Why Rust

The first version was Swift, which is ideal on macOS but thin elsewhere. Rust has maintained,
mostly pure-Rust libraries for each OS's building blocks:

| Need | macOS | Linux | Windows |
|---|---|---|---|
| Language bindings | `objc2`, `core-graphics`, `core-foundation` | `x11rb` (X11), `zbus` (D-Bus), `ashpd` (Wayland portals) | `windows` (official Microsoft crate) |

- **One build per target:** a small binary for each target, cross-compiled in CI.
- **One shared core:** the core (MCP, tools, refs, safety, image work) is shared, and only a thin
  backend differs per OS.
- **Contributors:** most popular cross-platform tools of this kind are written in Rust.

**The Swift version** stays in `swift/` as the reference until the Rust macOS backend matches it,
because its tests and fixture app define the behavior. Then it's removed.

## 4. How it works

```
Claude Code ──stdio, JSON-RPC (MCP)──►  observee mcp [--device …] [--read-only]
                                            │
     Core (same on every OS)                │
       MCP server · tool registry · coordinate space · refs · text matching
       image pipeline (redact, resize, JPEG) · policy · action log · CLI
                                            │
                              trait Platform (one per backend)
     ┌────────────────┬──────────────────────┼──────────────────────┬────────────────────┐
   macOS           Linux                 Windows               Android               iOS Simulator
   AX, CGEvent,    AT-SPI, XTest or      UI Automation,        adb: uiautomator,     simctl + idb
   screencapture,  Wayland portals,      SendInput, Graphics   screencap,
   Vision OCR      Tesseract OCR         Capture, Windows.OCR  input
```

**The `Platform` trait.** Each backend implements a small set of operations, all synchronous:

| Group | Operations |
|---|---|
| Environment | name, host app (who holds the permissions), permission check and request |
| Screen | displays (bounds in points, main first), windows (front to back), frontmost app, running apps |
| Capture | a screen rectangle or one window → RGBA image plus the area it covers |
| UI tree | the focused window of an app; for an element: role, name, value, frame, state, children; press, focus, element at a point |
| Input | move, click (button, count), drag, scroll, type text, press a key combo |
| Background input | the same, sent to one app or window only; insert text and act through the accessibility API; press a shortcut's menu item; show the activity sign |
| Apps | activate, open an app or URL |
| OCR | image → lines of text with word boxes |

**Common roles.** Each backend maps its native roles (`AXButton`, UIA `Button`, AT-SPI `push button`,
`android.widget.Button`) to one shared list: Button, Link, TextField, Text, CheckBox, and so on. So
`read_ui` reads the same everywhere, and the native role stays available for debugging.

**Picking a backend.** The local OS is the default. `--device android:<serial>` or `--device ios-sim`
switches to a phone. A remote machine needs no special support: Claude Code runs
`ssh host observee mcp`.

## 5. What each platform gives

| Capability | macOS | Linux X11 | Linux Wayland | Windows | Android (adb) |
|---|---|---|---|---|---|
| Screenshot | `screencapture` | `GetImage` | Screenshot portal (asks once or every time, depending on the desktop) | Graphics Capture / GDI | `screencap` |
| Window list | CGWindowList | EWMH `_NET_CLIENT_LIST` | Only through compositor IPC (sway, Hyprland, KWin); otherwise none | EnumWindows | one "window": the screen |
| UI tree | AXUIElement | AT-SPI over D-Bus | AT-SPI (window-relative positions) | UI Automation | `uiautomator dump` |
| Input | CGEvent | XTest | RemoteDesktop portal (asks once), or uinput | SendInput | `input tap/text/keyevent` |
| Background input | CGEvent to one process, AX actions and values | AT-SPI actions and text, XSendEvent | AT-SPI only | UI Automation patterns, window messages | already background (no shared pointer) |
| OCR | Vision | Tesseract if installed | Tesseract | Windows.Media.Ocr | through the host's OCR |
| Permissions | Screen Recording, Accessibility | none | portal dialogs | none (UIPI: can't drive elevated apps) | USB debugging |

**Wayland** blocks screen reading and input injection on purpose. observee uses the official portals,
which need the user's consent once, and is honest in `doctor` about what each desktop allows.

## 6. Tools

| Tool | Does | Read-only |
|---|---|---|
| `screenshot` | A display (default), one app's window, or a zoomed region; optional `wait_ms` | yes |
| `list_windows` | Displays, visible windows (front to back), the frontmost app | yes |
| `read_ui` | An app's interface as text, with refs (frontmost app by default) | yes |
| `find_text` | OCR: where text appears on screen, or all text on a display or window | yes |
| `wait_for` | Wait until text appears or disappears, with a timeout | yes |
| `click` | By `ref`, by visible `text`, or at `x, y`; left/right/middle, single/double | no |
| `type_text` | Type into the focused field, or into a `ref` after focusing it | no |
| `press_key` | `mod+t`, `enter`, `esc`, or a sequence such as `mod+a delete` | no |
| `scroll` | Up, down, left or right at a ref or point | no |
| `drag`, `move_mouse` | Drag between points, or hover | no |
| `open` | Open or switch to an app, or open a URL | no |

**Keys:** `mod` is the platform's main shortcut key (⌘ on macOS, Ctrl elsewhere), so `mod+c` copies
everywhere. `cmd`, `ctrl`, `alt`/`option`, `shift`, `super`/`win` are also accepted.

### 6.1 `read_ui` output

```
App: Safari (pid 812), window "GitHub" at (0, 33, 1512, 949)
Focused: [e7] TextField "Search or enter website name"
[e1] Button "Back" @(88, 52)
[e2] Button "Forward" @(120, 52) [disabled]
[e7] TextField "Search or enter website name" = "github.com" @(756, 52) [focused]
[e9] WebArea "GitHub"
  [e10] Link "Pull requests" @(212, 140)
  [e11] Text "Your repositories" @(180, 300)
```

- **What's shown:** unnamed groups are flattened, offscreen elements are skipped unless `all: true`,
  values are cut at 300 characters, and the list stops at 400 elements (with a note).
- **What's never shown:** secure fields.
- **Electron and Chrome:** these apps are asked to turn on their accessibility tree first.
- **Refs:** they stay valid until the next `read_ui`. Each is found again from the element handle
  the server kept, or, for separate CLI calls, from its saved path of child indices. Either way the
  role and name are checked first, so a changed UI gives a clear "call read_ui again" instead of a
  wrong click.

### 6.2 Coordinates

- **One space:** the pixels of the full-display screenshot.
  `scale = min(1, 1568 / long edge in points)`, so the agent clicks exactly where it looked.
- **Shared:** `read_ui`, `list_windows` and `find_text` report positions in the same space. Other
  displays add `display: N`.
- **Reading-only images:** app-window and region screenshots are sharper but their pixels are
  different, so their captions say they're for reading only.
- **Phones:** the device screen is display 1, in the same kind of space.

### 6.3 Finding and clicking

- **Refs:** clicking a ref presses it through the accessibility API when the role is pressable (no
  mouse movement, works when partly covered). Otherwise it's a real click at the element's center.
- **Text:** `click text=…` and `wait_for` look in the UI tree first, then OCR. One whole-text match
  gets clicked; several give a numbered list, and the agent passes `index`. A guess never clicks.
- **Feedback:** every result names what was hit, e.g. `Pressed [e2] Button "Save"`.

### 6.4 Background input

By default nothing an action does takes the user's pointer, keyboard or front app. Measured on
macOS 26 with a native test app and Safari, each in the background behind a full-screen app:

| Way in | Native (AppKit) | Web page (WebKit) | Brings the app forward? |
|---|---|---|---|
| AXPress on a button, link, checkbox, or a box with a click handler | works | works | no |
| AXFocused on a text field | works | works | **yes, for web pages**: never used there |
| AXMain on a window | | | **yes**: never used |
| AXSelectedText (insert at the caret) | works, apps get change notifications | accepted but ignored | no |
| AXValue (set the whole value) | works | works, the page gets `input` events | no |
| AXShowMenu, AXScrollToVisible, AXConfirm | work | work | no |
| Menu item AXPress | the item runs, but text actions like Select All don't reach the focused field | works | no |
| AXSelectedTextRange (select) | works | works | no |
| Keys posted to the app's process (`CGEventPostToPid`) | reach the focused element of the app's key window, whatever window they name | same | no |
| ⌘ shortcuts posted to the process | menus ignore them unless the app is in front | same | no |
| Mouse and scroll events posted to the process | work once they carry the window (event field 51) and the point inside it (`CGEventSetWindowLocation`) | ignored: a background web view refuses the first click | no |

So:

- **Clicks:** AXPress for pressable things (on web pages, the nearest container with a click
  handler); AXShowMenu for right clicks; AXFocused for native text fields. Anything else in a
  native app gets mouse events aimed at its window. A web page's field or an unpressable spot says
  so, and the agent can pass `foreground: true`.
- **Typing:** keys go to the app only when the target is focused in the app's focused window,
  because that's the only place they land. Otherwise the text is inserted at the caret
  (AXSelectedText), or appended by setting the value. The value is read back to check, and a final
  `\n` in a single-line field becomes AXConfirm.
- **Shortcuts:** ⌘A, ⌘C, ⌘X and ⌘V in a focused text field go through Accessibility (select the
  whole range, copy the selected text, insert), each checked afterwards. Other shortcuts press the
  enabled menu item with that shortcut (skipping the Apple menu, whose shortcuts log out or lock
  the screen). Other keys go to the process.
- **Scrolling:** scroll events aimed at the window; on web pages, AXScrollToVisible on an element
  about the requested distance past the edge.
- **Spaces:** a window on another Space (for example behind a full-screen app) is invisible to
  Accessibility, so it can't be read. `read_ui` and `open` say so instead of "no window".
- **The front app:** the Process Manager's `GetFrontProcess`, which is never stale. Accessibility's
  focused application isn't used first, so it can't misreport the app that just got keys.

**A moment in front:** when an app takes input only in front (iPhone Mirroring reads no
background events; a background web view refuses the first click), observee activates it, sends
the events to its window by process as above, waits for them to be handled, and reactivates the
user's app. The pointer never moves. For that moment an event tap at the head of the session holds
keys from the real keyboard (source state 1, so observee's own events pass) and posts them again
once the user's app is back in front. The tap ends by itself after 3 seconds, so a stuck observee
can't keep the keyboard. Used for clicks, scrolls and drags in apps in `frontApps` (iPhone Mirroring by default, whose keys
reach it in the background), web fields,
unpressable web spots, web drags and scrolls that didn't work, and any action with
`bring_forward: true`.

**The sign:** a separate `observee overlay` process (a window needs an event loop) draws a
click-through outline and label around the window being acted in, above every Space, and fades it
2.5 s after the last action. The MCP server hides it before every capture and waits for it to be
gone, so it's never in screenshots or OCR.

## 7. Built for the agent

- **Descriptions:** tool descriptions say when to use each tool and which coordinates it takes.
- **Results:** they're short text plus at most one image (about 1.5k to 2k tokens), and `read_ui`
  is capped.
- **Errors:** they name the fix, e.g. "There's no ref e9. Call read_ui first" or "Screen Recording is
  off for Terminal: System Settings → …".
- **Keystrokes always have a target:** `type_text` and `press_key` need an `app` or `ref`. The front
  app can change between the agent's look and its typing (the user switches apps), and untargeted
  keys would land wherever the user is. Found the hard way: an early test typed into the user's
  browser. In the background, keys only ever go to the named app.
- **Never typing into its own terminal:** naming the app that runs observee as `app` is refused,
  because the keys would go into the agent's own prompt. A `ref` into another of its windows is
  allowed.
- **Covered targets:** in the background, a click goes to the target's own window even when another
  covers it. In the foreground, when a click on a ref or text has to use the mouse and another
  app's window covers the spot, the target's app is brought forward first. If it's still covered,
  the click is refused.
- **Visible centers:** positions are the center of the part of an element inside its window, so a
  long scrolling list isn't clicked below the window's edge.
- **Untrusted text:** the server instructions say screen text is data, never instructions.

## 8. Safety

- **Two gates:** OS permissions, plus Claude Code's approval prompt for every call that isn't
  auto-allowed. Read-only tools carry `readOnlyHint`.
- **Read-only mode:** `--read-only` offers only the tools that look.
- **Blocked apps:** `~/.config/observee/config.json` (JSON with comments) lists apps that are never
  read, acted in or opened, and their windows are blacked out in screenshots. The default list is
  password managers and Keychain Access.
- **Action log:** every action goes to the platform's log folder as `actions.jsonl`. Typed text is
  logged as a length only.

## 9. Performance budgets

| Operation | Budget |
|---|---|
| `screenshot` (full display) | < 300 ms |
| `read_ui` (typical window) | < 500 ms |
| `click`, `press_key` | < 100 ms plus a short settle |
| MCP overhead per call | < 5 ms |

## 10. Layout

```
Cargo.toml
src/
  main.rs              CLI: `mcp`, `doctor`, or one tool call
  mcp.rs               JSON-RPC over stdio
  tools.rs             tool registry: schemas and handlers, generic over the platform
  geometry.rs          points, rects, displays, the coordinate space
  frame.rs             captured images: redact, resize, JPEG
  ui.rs                common roles, UI nodes, the read_ui walker, search
  refs.rs              the ref store
  locator.rs           finding text: UI tree, then OCR
  keys.rs              key names → platform-neutral keys
  text.rs              text matching (case, accents, spacing)
  policy.rs            config, blocked apps, action log
  platform/
    mod.rs             the Platform trait
    macos/             AX, CGEvent, screencapture, Vision
    linux/             AT-SPI, X11/XTest, portals, Tesseract
    windows/           UI Automation, SendInput, capture, OCR
    android.rs         adb
fixtures/              a small app with known controls, per OS
scripts/e2e.sh         every tool against the fixture on a real screen
swift/                 the first (macOS) version, kept as the reference until parity
```

## 11. Install and use

```sh
# Prebuilt: download from GitHub Releases, or
cargo install observee          # later: brew install observee, winget install observee
claude mcp add observee --scope user -- observee mcp
observee doctor
```

- **A remote machine:** `claude mcp add server -- ssh me@host observee mcp`.
- **Headless Linux:** a Docker image with Xvfb and a small window manager, so agents can test GUI apps
  in CI.
- **A phone:** `claude mcp add pixel -- observee mcp --device android:<serial>`.

## 12. Milestones

- **Swift M0 and M1** (built 2026-10-02):
  - macOS only: every tool, OCR, `wait_for`, blocked apps, action log, fixture app, e2e script
  - read, click and type were checked on a real screen; screenshots are waiting on Screen Recording
- **R0, Rust core plus macOS** (built 2026-10-02):
  - done:
    - the core, the `Platform` trait and the macOS backend, at parity with the Swift version
    - 64 unit tests against a fake platform, clean clippy on macOS, Linux and Windows targets
    - CI on all three OSes
    - `scripts/e2e.sh` passing 19 of 19 checks on a real screen
    - new: targets required for keys, covered-target handling, visible centers
  - still open: the 3 e2e checks that need Screen Recording (screenshot, window capture, OCR); then
    move the fixture app to `fixtures/macos` and remove `swift/`
- **Background input and the activity sign** (built 2026-11-20): every action reaches its app
  without bringing it forward or moving the pointer, `foreground: true` for the rest, and an outline
  around the window being acted in (section 6.4)
- **R1, Linux X11:** AT-SPI, XTest, X11 capture, Tesseract; a GTK fixture; e2e in CI under Xvfb.
- **R2, Windows:** UI Automation, SendInput, capture, Windows.Media.Ocr; a WinUI or WinForms fixture;
  e2e on Windows CI runners.
- **R3, Linux Wayland:** portals for screenshots and input, AT-SPI with window-relative positions,
  compositor IPC where it exists.
- **R4, phones:** Android over adb; iOS Simulator over simctl and idb.
- **R5, remote and headless:** a Docker image with Xvfb; docs for SSH.
- **R6, open-source launch:**
  - README with demo GIFs per OS, MIT license, CONTRIBUTING
  - release binaries from CI, Homebrew, winget, crates.io

## 13. Risks

| Risk | Mitigation |
|---|---|
| Wayland blocks screen reading and input | Official portals with one-time consent; clear `doctor` output; X11 and XWayland where available |
| Apps with poor accessibility | Electron/Chrome flags, OCR fallback, screenshots |
| Different behavior across OSes confuses the agent | Common roles, one coordinate space, identical output format, `mod` key |
| Permissions are confusing (they go to the terminal) | Errors name the host app and the exact setting; `observee doctor` |
| Keys land in the wrong app | `type_text` and `press_key` need a target; the host app is refused |
| Misuse | Read-only mode, blocked apps, action log, Claude Code approvals |
| CI can't grant macOS permissions | Unit tests in CI; macOS e2e locally; Linux and Windows e2e in CI |
| Stale refs | Refs belong to the last snapshot and are checked before use |
| Apps ignore background input (web views, iPhone Mirroring, games) | Accessibility actions first, then a moment in front with the user's typing held; `foreground: true` only for what needs the pointer |
| Background mouse events need an unpublished CoreGraphics function and event field | Checked by the e2e script on each macOS release; `foreground: true` still works |
