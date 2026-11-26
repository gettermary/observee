import AppKit
import ApplicationServices

enum Content {
    case text(String)
    case image(Shot)
}

struct ToolResult {
    var content: [Content]
    var isError = false

    static func text(_ text: String) -> ToolResult {
        ToolResult(content: [.text(text)])
    }
}

/// A tool call's arguments, forgiving about types: models sometimes send numbers as strings.
struct Arguments {
    let values: JSON

    func string(_ key: String) -> String? {
        switch values[key] {
        case .string(let value): value.isEmpty ? nil : value
        case .int(let value): String(value)
        case .double(let value): format(value)
        case .bool(let value): String(value)
        default: nil
        }
    }

    func double(_ key: String) -> Double? { values[key]?.double }
    func int(_ key: String) -> Int? { values[key]?.int }
    func bool(_ key: String) -> Bool? { values[key]?.bool }

    func requiredString(_ key: String) throws -> String {
        guard let value = string(key) else { throw ToolError("Missing \(key).") }
        return value
    }

    func requiredDouble(_ key: String) throws -> Double {
        guard let value = double(key) else { throw ToolError("Missing \(key) (a number).") }
        return value
    }
}

struct Tool {
    let name: String
    let title: String
    let description: String
    let readOnly: Bool
    let properties: JSON
    let required: [String]
    let run: (Arguments) throws -> ToolResult

    var definition: JSON {
        var schema: [String: JSON] = ["type": "object", "properties": properties]
        if !required.isEmpty { schema["required"] = .array(required.map(JSON.string)) }
        return [
            "name": .string(name),
            "title": .string(title),
            "description": .string(description),
            "inputSchema": .object(schema),
            "annotations": ["title": .string(title), "readOnlyHint": .bool(readOnly)],
        ]
    }
}

/// Every tool observee offers. MCP and the command line both call `call(_:arguments:)`.
final class Toolbox {
    private(set) var tools: [Tool] = []
    private let refs: RefStore
    private let loadPolicy: () -> Policy
    /// Reloaded at the start of every call, so config edits apply right away.
    private var policy = Policy()

    init(readOnly: Bool = false, refs: RefStore = RefStore(), loadPolicy: @escaping () -> Policy = { Policy.load() }) {
        self.refs = refs
        self.loadPolicy = loadPolicy
        tools = makeTools().filter { !readOnly || $0.readOnly }
    }

    func call(_ name: String, arguments: JSON) -> ToolResult {
        guard let tool = tools.first(where: { $0.name == name }) else {
            return ToolResult(content: [.text("There's no tool named \(name).")], isError: true)
        }
        policy = loadPolicy()
        let result: ToolResult
        do {
            result = try tool.run(Arguments(values: arguments))
        } catch {
            result = ToolResult(content: [.text(String(describing: error))], isError: true)
        }
        if !tool.readOnly, policy.auditLog {
            AuditLog.record(tool: name, arguments: arguments, result: result)
        }
        return result
    }

    // MARK: Tools

    private func makeTools() -> [Tool] {
        let display: JSON = ["type": "integer", "description": "Display number from list_windows. Default 1, the main display."]
        let x: JSON = ["type": "number", "description": "Pixels from the left of a full-display screenshot."]
        let y: JSON = ["type": "number", "description": "Pixels from the top of a full-display screenshot."]
        let ref: JSON = ["type": "string", "description": "An element ref from read_ui, like e12."]
        let app: JSON = ["type": "string", "description": "Bring this app to the front first, by name."]

        return [
            Tool(
                name: "screenshot", title: "Screenshot", description: """
                    See the screen. With no arguments, captures the main display; its pixels are the x, y \
                    coordinates that click, drag, scroll and move_mouse take. `app` captures just that app's \
                    window and `region` zooms into part of a display; both are sharper but for reading only, \
                    since their pixels aren't click coordinates.
                    """,
                readOnly: true,
                properties: [
                    "display": display,
                    "app": ["type": "string", "description": "Capture only this app's front window, by name."],
                    "region": [
                        "type": "array", "items": ["type": "number"], "minItems": 4, "maxItems": 4,
                        "description": "[x, y, width, height] in full-display screenshot pixels, to zoom in.",
                    ],
                    "wait_ms": ["type": "integer", "description": "Wait first, e.g. for a page to load. At most 10000."],
                ],
                required: [], run: screenshot
            ),
            Tool(
                name: "list_windows", title: "List windows", description: """
                    List the displays, the frontmost app, and the visible windows from front to back with \
                    their positions in screenshot pixels.
                    """,
                readOnly: true, properties: [:], required: [], run: listWindows
            ),
            Tool(
                name: "read_ui", title: "Read app interface", description: """
                    Read an app's front window as text: buttons, fields, links, page text and their states, \
                    each with a ref like [e12] and its center @(x, y) in screenshot pixels. Cheaper and more \
                    exact than a screenshot. Pass refs to click, type_text and scroll. Refs last until the \
                    next read_ui. Defaults to the frontmost app.
                    """,
                readOnly: true,
                properties: [
                    "app": ["type": "string", "description": "App name. Default: the frontmost app."],
                    "max_elements": ["type": "integer", "description": "Stop after this many elements. Default 400."],
                    "all": ["type": "boolean", "description": "Include elements scrolled out of view."],
                ],
                required: [], run: readUI
            ),
            Tool(
                name: "find_text", title: "Find text on screen", description: """
                    Read text from the screen's pixels with on-device text recognition, for apps read_ui \
                    can't read (games, canvases, remote desktops, images). With `text`, returns where it \
                    appears on every display, as @(x, y) click coordinates. Without it, returns all text on \
                    one display or app window, top to bottom.
                    """,
                readOnly: true,
                properties: [
                    "text": ["type": "string", "description": "What to look for. Case and accents are ignored."],
                    "app": ["type": "string", "description": "Only look in this app's front window."],
                    "display": ["type": "integer", "description": "Only look on this display."],
                ],
                required: [], run: findText
            ),
            Tool(
                name: "wait_for", title: "Wait for text", description: """
                    Wait until text appears (or, with gone: true, disappears) in the front app or on screen, \
                    e.g. after starting a build or loading a page. Checks Accessibility first, then pixels.
                    """,
                readOnly: true,
                properties: [
                    "text": ["type": "string"],
                    "gone": ["type": "boolean", "description": "Wait for the text to disappear instead."],
                    "app": ["type": "string", "description": "Look only in this app. Default: the frontmost app, then the whole screen."],
                    "timeout_ms": ["type": "integer", "description": "Default 10000, at most 60000."],
                ],
                required: ["text"], run: waitFor
            ),
            Tool(
                name: "click", title: "Click", description: """
                    Click an element by ref (preferred), by visible text, or at x, y. Refs and text matches \
                    are pressed through Accessibility when possible, which doesn't move the mouse. Says \
                    what was clicked.
                    """,
                readOnly: false,
                properties: [
                    "ref": ref,
                    "text": ["type": "string", "description": "Visible text to click, e.g. \"Sign in\"."],
                    "index": ["type": "integer", "description": "Which match to click when text matches several (1 is the first)."],
                    "app": ["type": "string", "description": "With text: look in this app. Default: the frontmost app, then the screen."],
                    "x": x, "y": y, "display": display,
                    "button": ["type": "string", "enum": ["left", "right", "middle"], "description": "Default left."],
                    "clicks": ["type": "integer", "description": "2 for a double click. Default 1."],
                ],
                required: [], run: click
            ),
            Tool(
                name: "type_text", title: "Type text", description: """
                    Type text into the focused field, or into `ref` after focusing it. "\\n" presses Return.
                    """,
                readOnly: false,
                properties: [
                    "text": ["type": "string"],
                    "ref": ref,
                    "app": app,
                    "submit": ["type": "boolean", "description": "Press Return afterwards."],
                ],
                required: ["text"], run: typeText
            ),
            Tool(
                name: "press_key", title: "Press keys", description: """
                    Press a key or shortcut in the frontmost app, e.g. "cmd+t", "enter", "esc", "cmd+shift+]". \
                    Separate presses with spaces: "cmd+a delete".
                    """,
                readOnly: false,
                properties: ["keys": ["type": "string"], "app": app],
                required: ["keys"], run: pressKey
            ),
            Tool(
                name: "scroll", title: "Scroll", description: """
                    Scroll the thing under an element (ref) or a point (x, y). Each step is about 60 points.
                    """,
                readOnly: false,
                properties: [
                    "direction": ["type": "string", "enum": ["up", "down", "left", "right"]],
                    "steps": ["type": "integer", "description": "Default 5."],
                    "ref": ref, "x": x, "y": y, "display": display,
                ],
                required: ["direction"], run: scroll
            ),
            Tool(
                name: "drag", title: "Drag", description: "Drag with the left button from x, y to to_x, to_y.",
                readOnly: false,
                properties: [
                    "x": x, "y": y,
                    "to_x": ["type": "number"], "to_y": ["type": "number"],
                    "display": display,
                ],
                required: ["x", "y", "to_x", "to_y"], run: drag
            ),
            Tool(
                name: "move_mouse", title: "Move mouse", description: "Move the pointer to x, y, e.g. to show a hover menu.",
                readOnly: false,
                properties: ["x": x, "y": y, "display": display],
                required: ["x", "y"], run: moveMouse
            ),
            Tool(
                name: "open", title: "Open", description: """
                    Open or switch to an app, open a URL in the default browser, or both (a URL in a given app).
                    """,
                readOnly: false,
                properties: [
                    "app": ["type": "string", "description": "App name, e.g. Safari or Xcode."],
                    "url": ["type": "string", "description": "A URL or file path."],
                ],
                required: [], run: open
            ),
        ]
    }

    // MARK: Looking

    private func screenshot(_ arguments: Arguments) throws -> ToolResult {
        try Permissions.requireScreenRecording()
        if let wait = arguments.int("wait_ms") { sleep(milliseconds: min(wait, 10_000)) }
        let screen = Screen.current()
        let blocked = policy.blockedWindows()
        let blockedNote = blocked.isEmpty ? "" : " Blacked out (blocked apps): \(Set(blocked.map(\.app)).sorted().joined(separator: ", "))."

        if let name = arguments.string("app") {
            let window = try frontWindow(of: name)
            try policy.check(AppRef(pid: window.pid, name: window.app))
            let shot = try Capture.window(window).shot(longestEdge: Int(Screen.maxEdge))
            let title = window.title.isEmpty ? "" : " \(quoted(window.title, limit: 120))"
            return ToolResult(content: [
                .text("\(window.app) window\(title), \(shot.width)×\(shot.height). For reading only: these pixels aren't click coordinates."),
                .image(shot),
            ])
        }

        let display = try screen.display(arguments.int("display"))
        if let region = arguments.values["region"] {
            guard let numbers = region.array?.compactMap(\.double), numbers.count == 4 else {
                throw ToolError("region must be [x, y, width, height].")
            }
            let rect = display.toScreen(CGRect(x: numbers[0], y: numbers[1], width: numbers[2], height: numbers[3]))
                .intersection(display.bounds)
            guard !rect.isNull, rect.width >= 1, rect.height >= 1 else {
                throw ToolError("That region is outside display \(display.number) (\(display.imageWidth)×\(display.imageHeight)).")
            }
            let shot = try Capture.screen(rect).redacting(blocked.map(\.bounds)).shot(longestEdge: Int(Screen.maxEdge))
            return ToolResult(content: [
                .text("Zoomed into \(screen.label(rect)) at \(shot.width)×\(shot.height). For reading only: these pixels aren't click coordinates.\(blockedNote)"),
                .image(shot),
            ])
        }

        let shot = try Capture.screen(display.bounds).redacting(blocked.map(\.bounds))
            .shot(size: (display.imageWidth, display.imageHeight))
        let name = display.isMain ? "Main display" : "Display \(display.number)"
        let usage = display.isMain ? "" : " with display: \(display.number)"
        var note = "\(name), \(shot.width)×\(shot.height). Positions in this image are the x, y for click, drag, scroll and move_mouse\(usage)."
        if screen.displays.count > 1 { note += " This Mac has \(screen.displays.count) displays." }
        return ToolResult(content: [.text(note + blockedNote), .image(shot)])
    }

    private func listWindows(_ arguments: Arguments) throws -> ToolResult {
        let screen = Screen.current()
        var lines = ["Displays (x, y are pixels in that display's screenshot):"]
        for display in screen.displays {
            let main = display.isMain ? " (main)" : ""
            lines.append("  \(display.number)\(main): screenshot \(display.imageWidth)×\(display.imageHeight), screen \(format(display.bounds.width))×\(format(display.bounds.height)) points")
        }
        if let front = Apps.frontmost() { lines.append("Frontmost app: \(front.name)") }
        lines.append("Windows, front to back, as (x, y, width, height):")
        for window in Windows.visible() {
            let title = if policy.isBlocked(pid: window.pid, name: window.app) {
                " (blocked)"
            } else {
                window.title.isEmpty ? "" : " \(quoted(window.title, limit: 100))"
            }
            lines.append("  \(window.app)\(title) \(screen.label(window.bounds))")
        }
        if !CGPreflightScreenCaptureAccess() {
            lines.append("Window titles are hidden because Screen Recording is off for \(Permissions.hostApp).")
        }
        return .text(lines.joined(separator: "\n"))
    }

    private func readUI(_ arguments: Arguments) throws -> ToolResult {
        try Permissions.requireAccessibility()
        let app = try arguments.string("app").map(Apps.find) ?? Apps.frontmost()
        guard let app else { throw ToolError("Couldn't tell which app is in front. Pass app.") }
        try policy.check(app)
        let limit = min(max(arguments.int("max_elements") ?? 400, 20), 5000)
        let snapshot = try UITree.snapshot(
            of: app, screen: Screen.current(), includeOffscreen: arguments.bool("all") ?? false, limit: limit
        )
        refs.replace(with: snapshot.refs)
        return .text(snapshot.text)
    }

    private func findText(_ arguments: Arguments) throws -> ToolResult {
        try Permissions.requireScreenRecording()
        let screen = Screen.current()
        let query = arguments.string("text")
        let blocked = policy.blockedWindows().map(\.bounds)

        let captures: [Capture]
        var place: String
        if let name = arguments.string("app") {
            let window = try frontWindow(of: name)
            try policy.check(AppRef(pid: window.pid, name: window.app))
            captures = [try Capture.window(window)]
            place = "\(window.app)'s window"
        } else if let number = arguments.int("display") ?? (query == nil ? 1 : nil) {
            let display = try screen.display(number)
            captures = [try Capture.screen(display.bounds).redacting(blocked)]
            place = "display \(display.number)"
        } else {
            captures = try screen.displays.map { try Capture.screen($0.bounds).redacting(blocked) }
            place = screen.displays.count > 1 ? "all \(screen.displays.count) displays" : "the screen"
        }

        let found = try captures.flatMap { try OCR.recognize($0, matching: query) }
        guard let query else {
            guard !found.isEmpty else { return .text("No text found on \(place).") }
            let lines = found.prefix(400).map { "\(quoted($0.line, limit: 200)) @\(screen.label($0.center))" }
            let more = found.count > 400 ? "\n… and \(found.count - 400) more lines." : ""
            return .text("Text on \(place), top to bottom (via text recognition):\n" + lines.joined(separator: "\n") + more)
        }
        guard !found.isEmpty else {
            return .text("Didn't find \(quoted(query)) on \(place). Try read_ui, a screenshot, or different words.")
        }
        let lines = found.prefix(50).enumerated().map { index, match in
            "\(index + 1). \(quoted(match.line, limit: 120)) @\(screen.label(match.center))"
        }
        let count = found.count == 1 ? "1 match" : "\(found.count) matches"
        return .text("\(count) for \(quoted(query)) on \(place):\n" + lines.joined(separator: "\n"))
    }

    private func waitFor(_ arguments: Arguments) throws -> ToolResult {
        let text = try arguments.requiredString("text")
        let gone = arguments.bool("gone") ?? false
        let timeout = Double(min(max(arguments.int("timeout_ms") ?? 10_000, 0), 60_000)) / 1000
        let app = try arguments.string("app").map(Apps.find)
        try policy.check(app)

        let start = Date()
        while true {
            let screen = Screen.current()
            let found = try Locator.find(text, app: app, policy: policy, screen: screen)
            let elapsed = Date().timeIntervalSince(start)
            if found.isEmpty == gone {
                let seconds = String(format: "%.1f s", elapsed)
                guard let first = found.first else { return .text("\(quoted(text)) is gone after \(seconds).") }
                return .text("Found \(quoted(text)) after \(seconds): \(first.summary) @\(screen.label(first.center)).")
            }
            if elapsed >= timeout { break }
            sleep(milliseconds: 400)
        }
        let state = gone ? "is still there" : "didn't appear"
        return ToolResult(content: [.text("Timed out after \(format(timeout)) s: \(quoted(text)) \(state).")], isError: true)
    }

    // MARK: Acting

    private func click(_ arguments: Arguments) throws -> ToolResult {
        try Permissions.requireAccessibility()
        let button: CGMouseButton = switch arguments.string("button") ?? "left" {
        case "left": .left
        case "right": .right
        case "middle": .center
        case let other: throw ToolError("Unknown button \(other). Use left, right or middle.")
        }
        let count = min(max(arguments.int("clicks") ?? 1, 1), 3)
        let simple = button == .left && count == 1
        let screen = Screen.current()

        if let ref = arguments.string("ref") {
            let (element, record) = try refs.resolve(ref)
            try policy.check(AppRef(pid: record.pid, name: Apps.name(of: record.pid)))
            if simple, Locator.isPressable(record.role), press(element) {
                return .text("Pressed [\(record.ref)] \(record.summary).")
            }
            guard let center = AX.node(element)?.center else {
                throw ToolError("\(record.ref) has no position on screen. Scroll it into view or call read_ui again.")
            }
            Input.click(at: center, button: button, count: count)
            sleep(milliseconds: 150)
            return .text("Clicked [\(record.ref)] \(record.summary) at \(screen.label(center)).")
        }

        if let text = arguments.string("text") {
            let app = try arguments.string("app").map(Apps.find)
            try policy.check(app)
            let candidate = try pick(text, from: Locator.find(text, app: app, policy: policy, screen: screen), index: arguments.int("index"), screen: screen)
            try policy.check(point: candidate.center)
            if simple, let element = candidate.element, let role = candidate.role, Locator.isPressable(role), press(element) {
                return .text("Pressed \(candidate.summary) (found by text).")
            }
            Input.click(at: candidate.center, button: button, count: count)
            sleep(milliseconds: 150)
            return .text("Clicked \(candidate.summary) at \(screen.label(candidate.center)).")
        }

        let point = try screen.point(
            x: arguments.requiredDouble("x"), y: arguments.requiredDouble("y"), display: arguments.int("display")
        )
        try policy.check(point: point)
        let target = UITree.summary(at: point)
        Input.click(at: point, button: button, count: count)
        sleep(milliseconds: 150)
        return .text("Clicked \(screen.label(point))\(target.map { " on \($0)" } ?? "").")
    }

    private func typeText(_ arguments: Arguments) throws -> ToolResult {
        try Permissions.requireAccessibility()
        let text = try arguments.requiredString("text")
        var target = ""
        if let ref = arguments.string("ref") {
            let (element, record) = try refs.resolve(ref)
            let app = AppRef(pid: record.pid, name: Apps.name(of: record.pid))
            try policy.check(app)
            try Apps.activate(app)
            if !AX.focus(element) {
                guard let center = AX.node(element)?.center else { throw ToolError("Couldn't focus \(record.ref).") }
                Input.click(at: center)
            }
            sleep(milliseconds: 50)
            target = " into [\(record.ref)] \(record.summary)"
        } else if let name = arguments.string("app") {
            let app = try Apps.find(name)
            try policy.check(app)
            try Apps.activate(app)
        } else {
            try policy.check(Apps.frontmost())
        }
        Input.type(text)
        let submit = arguments.bool("submit") == true
        if submit { Input.press(Keys.code("return")!, flags: []) }
        sleep(milliseconds: 100)
        return .text("Typed \(text.count) characters\(target)\(submit ? " and pressed Return" : "").")
    }

    private func pressKey(_ arguments: Arguments) throws -> ToolResult {
        try Permissions.requireAccessibility()
        let keys = try arguments.requiredString("keys")
        let combos = try Keys.parse(keys)
        if let name = arguments.string("app") {
            let app = try Apps.find(name)
            try policy.check(app)
            try Apps.activate(app)
        } else {
            try policy.check(Apps.frontmost())
        }
        for combo in combos { Input.press(combo.code, flags: combo.flags) }
        sleep(milliseconds: 150)
        let app = Apps.frontmost().map { " in \($0.name)" } ?? ""
        return .text("Pressed \(keys)\(app).")
    }

    private func scroll(_ arguments: Arguments) throws -> ToolResult {
        try Permissions.requireAccessibility()
        let raw = try arguments.requiredString("direction")
        guard let direction = ScrollDirection(rawValue: raw.lowercased()) else {
            throw ToolError("direction must be up, down, left or right.")
        }
        let steps = min(max(arguments.int("steps") ?? 5, 1), 50)
        let screen = Screen.current()
        let point: CGPoint
        if let ref = arguments.string("ref") {
            let (element, record) = try refs.resolve(ref)
            guard let center = AX.node(element)?.center else { throw ToolError("\(record.ref) has no position on screen.") }
            point = center
        } else if arguments.double("x") != nil || arguments.double("y") != nil {
            point = try screen.point(x: arguments.requiredDouble("x"), y: arguments.requiredDouble("y"), display: arguments.int("display"))
        } else {
            point = Input.mouseLocation
        }
        try policy.check(point: point)
        Input.scroll(at: point, direction: direction, steps: steps)
        sleep(milliseconds: 150)
        return .text("Scrolled \(direction.rawValue) \(steps) steps at \(screen.label(point)).")
    }

    private func drag(_ arguments: Arguments) throws -> ToolResult {
        try Permissions.requireAccessibility()
        let screen = Screen.current()
        let display = arguments.int("display")
        let start = try screen.point(x: arguments.requiredDouble("x"), y: arguments.requiredDouble("y"), display: display)
        let end = try screen.point(x: arguments.requiredDouble("to_x"), y: arguments.requiredDouble("to_y"), display: display)
        try policy.check(point: start)
        try policy.check(point: end)
        Input.drag(from: start, to: end)
        sleep(milliseconds: 150)
        return .text("Dragged from \(screen.label(start)) to \(screen.label(end)).")
    }

    private func moveMouse(_ arguments: Arguments) throws -> ToolResult {
        try Permissions.requireAccessibility()
        let screen = Screen.current()
        let point = try screen.point(x: arguments.requiredDouble("x"), y: arguments.requiredDouble("y"), display: arguments.int("display"))
        Input.move(to: point)
        sleep(milliseconds: 150)
        return .text("Moved the pointer to \(screen.label(point))\(UITree.summary(at: point).map { ", over \($0)" } ?? "").")
    }

    private func open(_ arguments: Arguments) throws -> ToolResult {
        let app = arguments.string("app")
        let url = arguments.string("url")
        guard app != nil || url != nil else { throw ToolError("Pass app, url, or both.") }
        if let app, policy.isBlocked(names: [app], bundleID: nil) {
            throw ToolError("observee won't open \(app): it's in blockedApps in \(Policy.configFile.path).")
        }
        let result = try Shell.run("/usr/bin/open", (app.map { ["-a", $0] } ?? []) + (url.map { [$0] } ?? []))
        guard result.status == 0 else {
            throw ToolError(result.output.isEmpty ? "open failed with status \(result.status)." : result.output)
        }
        // Give the app a moment to come forward before the agent looks.
        if let app, let found = try? Apps.find(app) { _ = Apps.waitUntilFrontmost(found.pid, milliseconds: 3000) }
        sleep(milliseconds: 300)
        let front = Apps.frontmost().map { " \($0.name) is now in front." } ?? ""
        return .text("Opened \([app, url].compactMap { $0 }.joined(separator: " → ")).\(front)")
    }

    // MARK: Helpers

    private func frontWindow(of name: String) throws -> WindowInfo {
        let windows = Windows.visible()
        guard let owner = Apps.bestMatch(name, in: windows, name: \.app),
              let window = windows.first(where: { $0.pid == owner.pid })
        else {
            throw ToolError("\(name) has no visible window. Visible apps: \(Set(windows.map(\.app)).sorted().joined(separator: ", ")).")
        }
        return window
    }

    /// One whole-text match is clicked; several need an index, so a guess never clicks the wrong one.
    private func pick(_ text: String, from candidates: [Candidate], index: Int?, screen: Screen) throws -> Candidate {
        guard !candidates.isEmpty else {
            throw ToolError("Didn't find \(quoted(text)) on screen. Try read_ui or a screenshot.")
        }
        if let index {
            guard candidates.indices.contains(index - 1) else {
                throw ToolError("index must be 1…\(candidates.count) for \(quoted(text)).")
            }
            return candidates[index - 1]
        }
        let exact = candidates.filter(\.exact)
        let pool = exact.isEmpty ? candidates : exact
        if pool.count == 1 { return pool[0] }
        let list = candidates.prefix(10).enumerated().map { "\($0.offset + 1). \($0.element.summary) @\(screen.label($0.element.center))" }
        throw ToolError("\(candidates.count) things match \(quoted(text)). Pass index, or click by ref or x, y:\n" + list.joined(separator: "\n"))
    }

    /// AXPress, counting a timeout as success: a press that opens a modal dialog often times out
    /// even though it worked.
    private func press(_ element: AXUIElement) -> Bool {
        guard AX.actions(element).contains("AXPress") else { return false }
        let result = AX.perform("AXPress", on: element)
        guard result == .success || result == .cannotComplete else { return false }
        sleep(milliseconds: 150)
        return true
    }
}
