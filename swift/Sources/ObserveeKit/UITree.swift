import AppKit
import ApplicationServices

/// What observee reads about one interface element.
struct UINode {
    let role: String
    let subrole: String?
    let title: String?
    let detail: String?
    let value: String?
    let placeholder: String?
    /// Whether a checkbox, radio button or switch is on.
    let isOn: Bool?
    /// In global screen points.
    let frame: CGRect?
    let children: [AXUIElement]
    let focused: Bool
    let enabled: Bool
    let selected: Bool

    var isSecure: Bool { role == "AXSecureTextField" || subrole == "AXSecureTextField" }

    var center: CGPoint? {
        guard let frame, frame.width > 0, frame.height > 0 else { return nil }
        return CGPoint(x: frame.midX, y: frame.midY)
    }

    /// The name a person would read: a text's content, otherwise its title or description.
    var label: String? {
        role == "AXStaticText" ? value ?? title ?? detail : title ?? detail
    }

    var kind: String {
        if role == "AXStaticText" { return "Text" }
        if let subrole, subrole != "AXUnknown" { return subrole.withoutAXPrefix }
        return role.withoutAXPrefix
    }

    var summary: String {
        label.map { "\(kind) \(quoted($0, limit: 80))" } ?? kind
    }
}

/// Thin wrappers over the C Accessibility API.
enum AX {
    private static let attributes = [
        "AXRole", "AXSubrole", "AXTitle", "AXDescription", "AXValue", "AXPlaceholderValue",
        "AXPosition", "AXSize", "AXChildren", "AXFocused", "AXEnabled", "AXSelected",
    ]
    private static let toggleRoles: Set = ["AXCheckBox", "AXRadioButton", "AXSwitch", "AXToggle"]

    static func application(_ pid: pid_t) -> AXUIElement {
        let app = AXUIElementCreateApplication(pid)
        // A frozen app would otherwise hang every call for the default six seconds.
        AXUIElementSetMessagingTimeout(app, 2)
        return app
    }

    /// Reads everything about an element in one round trip to its app. Nil if it no longer exists.
    static func node(_ element: AXUIElement) -> UINode? {
        var raw: CFArray?
        let options = AXCopyMultipleAttributeOptions(rawValue: 0)
        guard AXUIElementCopyMultipleAttributeValues(element, attributes as CFArray, options, &raw) == .success,
              let values = raw as? [AnyObject], values.count == attributes.count,
              let role = present(values[0]) as? String
        else { return nil }
        func at(_ name: String) -> AnyObject? {
            attributes.firstIndex(of: name).flatMap { present(values[$0]) }
        }
        let subrole = at("AXSubrole") as? String
        let isToggle = toggleRoles.contains(role) || subrole.map(toggleRoles.contains) == true
        let rawValue = at("AXValue")
        let isSecure = role == "AXSecureTextField" || subrole == "AXSecureTextField"
        let frame = point(at("AXPosition")).flatMap { origin in size(at("AXSize")).map { CGRect(origin: origin, size: $0) } }
        return UINode(
            role: role,
            subrole: subrole,
            title: text(at("AXTitle")),
            detail: text(at("AXDescription")),
            value: isSecure || isToggle ? nil : text(rawValue),
            placeholder: text(at("AXPlaceholderValue")),
            isOn: isToggle ? (rawValue as? NSNumber).map { $0.intValue == 1 } : nil,
            frame: frame,
            children: at("AXChildren") as? [AXUIElement] ?? [],
            focused: (at("AXFocused") as? NSNumber)?.boolValue ?? false,
            enabled: (at("AXEnabled") as? NSNumber)?.boolValue ?? true,
            selected: (at("AXSelected") as? NSNumber)?.boolValue ?? false
        )
    }

    static func element(_ element: AXUIElement, _ attribute: String) -> AXUIElement? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success,
              let value, CFGetTypeID(value) == AXUIElementGetTypeID()
        else { return nil }
        return (value as! AXUIElement)
    }

    static func elements(_ element: AXUIElement, _ attribute: String) -> [AXUIElement] {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success else { return [] }
        return value as? [AXUIElement] ?? []
    }

    static func bool(_ element: AXUIElement, _ attribute: String) -> Bool? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success else { return nil }
        return (value as? NSNumber)?.boolValue
    }

    static func pid(_ element: AXUIElement) -> pid_t? {
        var pid: pid_t = 0
        return AXUIElementGetPid(element, &pid) == .success ? pid : nil
    }

    static func actions(_ element: AXUIElement) -> [String] {
        var names: CFArray?
        guard AXUIElementCopyActionNames(element, &names) == .success else { return [] }
        return names as? [String] ?? []
    }

    static func perform(_ action: String, on element: AXUIElement) -> AXError {
        AXUIElementPerformAction(element, action as CFString)
    }

    static func focus(_ element: AXUIElement) -> Bool {
        AXUIElementSetAttributeValue(element, "AXFocused" as CFString, kCFBooleanTrue) == .success
    }

    static func element(at point: CGPoint) -> AXUIElement? {
        let system = AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(system, 1)
        var element: AXUIElement?
        guard AXUIElementCopyElementAtPosition(system, Float(point.x), Float(point.y), &element) == .success else { return nil }
        return element
    }

    static func focusedApplicationPID() -> pid_t? {
        let system = AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(system, 1)
        return element(system, "AXFocusedApplication").flatMap(pid)
    }

    /// Missing attributes come back as an error value in their slot.
    private static func present(_ value: AnyObject) -> AnyObject? {
        if value is NSNull { return nil }
        if CFGetTypeID(value) == AXValueGetTypeID(), AXValueGetType(value as! AXValue) == .axError { return nil }
        return value
    }

    private static func text(_ value: AnyObject?) -> String? {
        let raw: String? = switch value {
        case let string as String: string
        case let attributed as NSAttributedString: attributed.string
        case let number as NSNumber: number.stringValue
        default: nil
        }
        guard let raw else { return nil }
        let clean = raw.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return clean.isEmpty ? nil : String(clean.prefix(300)) + (clean.count > 300 ? "…" : "")
    }

    private static func point(_ value: AnyObject?) -> CGPoint? {
        guard let value, CFGetTypeID(value) == AXValueGetTypeID() else { return nil }
        var point = CGPoint.zero
        guard AXValueGetValue(value as! AXValue, .cgPoint, &point) else { return nil }
        return point
    }

    private static func size(_ value: AnyObject?) -> CGSize? {
        guard let value, CFGetTypeID(value) == AXValueGetTypeID() else { return nil }
        var size = CGSize.zero
        guard AXValueGetValue(value as! AXValue, .cgSize, &size) else { return nil }
        return size
    }
}

struct Snapshot {
    let text: String
    let refs: [RefEntry]
}

/// How to find an element again: its app, and its path of child indices from the window list.
struct RefRecord: Codable, Sendable, Equatable {
    let ref: String
    let pid: Int32
    let path: [Int]
    let role: String
    let summary: String
    let label: String?
}

struct RefEntry {
    let record: RefRecord
    let element: AXUIElement
}

struct FoundElement {
    let element: AXUIElement
    let node: UINode
    /// The whole label, value or title equals the query, not just contains it.
    let exact: Bool
}

enum UITree {
    static func snapshot(of app: AppRef, screen: Screen, includeOffscreen: Bool, limit: Int) throws -> Snapshot {
        let element = AX.application(app.pid)
        enableChromiumAccessibility(element)
        let windows = AX.elements(element, "AXWindows")
        guard let window = AX.element(element, "AXFocusedWindow") ?? AX.element(element, "AXMainWindow") ?? windows.first,
              let root = AX.node(window)
        else {
            throw ToolError("\(app.name) has no window that Accessibility can read. Take a screenshot instead.")
        }
        let walker = Walker(pid: app.pid, screen: screen, bounds: root.frame, includeOffscreen: includeOffscreen, limit: limit)
        let windowIndex = windows.firstIndex { CFEqual($0, window) } ?? 0
        for (index, child) in root.children.enumerated() {
            walker.visit(child, path: [windowIndex, index], indent: 0, depth: 1, parentLabel: nil)
        }

        var header = "App: \(app.name) (pid \(app.pid)), window"
        if let title = root.title { header += " \(quoted(title, limit: 120))" }
        if let frame = root.frame { header += " at \(screen.label(frame))" }
        var lines = [header]
        if let focused = AX.element(element, "AXFocusedUIElement") {
            if let entry = walker.refs.first(where: { CFEqual($0.element, focused) }) {
                lines.append("Focused: [\(entry.record.ref)] \(entry.record.summary)")
            } else if let node = AX.node(focused) {
                lines.append("Focused: \(node.summary)")
            }
        }
        lines += walker.lines
        if walker.lines.isEmpty {
            lines.append("No readable elements. This app may not support Accessibility; take a screenshot instead.")
        }
        if walker.truncated {
            lines.append("… stopped at \(limit) elements. Pass a larger max_elements, or take a screenshot.")
        }
        return Snapshot(text: lines.joined(separator: "\n"), refs: walker.refs)
    }

    /// Elements in an app's front window whose text contains `query`, in document order. Only what's
    /// in view counts, and secure fields are never compared.
    static func search(_ query: String, in app: AppRef, limit: Int = 5000) -> [FoundElement] {
        let element = AX.application(app.pid)
        enableChromiumAccessibility(element)
        guard let window = AX.element(element, "AXFocusedWindow") ?? AX.element(element, "AXMainWindow")
                ?? AX.elements(element, "AXWindows").first,
              let root = AX.node(window)
        else { return [] }

        var found: [FoundElement] = []
        var visited = 0
        func visit(_ element: AXUIElement, depth: Int) {
            guard visited < limit, depth <= 64, let node = AX.node(element) else { return }
            visited += 1
            if let frame = node.frame, frame.width > 0, frame.height > 0, let bounds = root.frame, !frame.intersects(bounds) {
                return
            }
            if !node.isSecure, node.center != nil {
                let texts = [node.label, node.value, node.title, node.detail, node.placeholder].compactMap { $0 }
                if texts.contains(where: { TextQuery.contains(query, $0) }) {
                    found.append(FoundElement(element: element, node: node, exact: texts.contains { TextQuery.isExact(query, $0) }))
                }
            }
            for child in node.children { visit(child, depth: depth + 1) }
        }
        for child in root.children { visit(child, depth: 1) }
        return found
    }

    /// What's under a screen point, for confirming what a click hit.
    static func summary(at point: CGPoint) -> String? {
        guard AXIsProcessTrusted(), let element = AX.element(at: point), let node = AX.node(element) else { return nil }
        guard let pid = AX.pid(element) else { return node.summary }
        return "\(node.summary) in \(Apps.name(of: pid))"
    }

    /// Electron and Chrome build their accessibility tree only when something asks for it.
    static func enableChromiumAccessibility(_ app: AXUIElement) {
        guard AX.bool(app, "AXManualAccessibility") != true,
              AXUIElementSetAttributeValue(app, "AXManualAccessibility" as CFString, kCFBooleanTrue) == .success
        else { return }
        sleep(milliseconds: 300)
    }
}

/// Walks a window's elements depth-first and writes one line per element worth reading.
private final class Walker {
    /// Never listed and never entered.
    private static let skippedRoles: Set = ["AXScrollBar", "AXSplitter", "AXGrowArea", "AXMenuBar", "AXRuler"]
    /// Listed only when they have a name; otherwise their children move up a level.
    private static let containerRoles: Set = [
        "AXGroup", "AXScrollArea", "AXSplitGroup", "AXLayoutArea", "AXLayoutItem", "AXUnknown", "AXRow",
        "AXCell", "AXColumn", "AXList", "AXOutline", "AXTable", "AXBrowser", "AXGrid", "AXTabGroup",
        "AXToolbar", "AXImage", "AXMatte",
    ]
    private static let maxDepth = 64
    private static let maxIndent = 12

    let pid: pid_t
    let screen: Screen
    let bounds: CGRect?
    let includeOffscreen: Bool
    let limit: Int
    private(set) var lines: [String] = []
    private(set) var refs: [RefEntry] = []
    private(set) var truncated = false

    init(pid: pid_t, screen: Screen, bounds: CGRect?, includeOffscreen: Bool, limit: Int) {
        self.pid = pid
        self.screen = screen
        self.bounds = bounds
        self.includeOffscreen = includeOffscreen
        self.limit = limit
    }

    func visit(_ element: AXUIElement, path: [Int], indent: Int, depth: Int, parentLabel: String?) {
        guard !truncated, depth <= Self.maxDepth, let node = AX.node(element),
              !Self.skippedRoles.contains(node.role)
        else { return }
        if !includeOffscreen, let frame = node.frame, frame.width > 0, frame.height > 0,
           let bounds, !frame.intersects(bounds) {
            return
        }

        var childIndent = indent
        var label = parentLabel
        if isWorthListing(node, parentLabel: parentLabel) {
            guard refs.count < limit else {
                truncated = true
                return
            }
            let ref = "e\(refs.count + 1)"
            lines.append(String(repeating: "  ", count: min(indent, Self.maxIndent)) + "[\(ref)] " + describe(node))
            let record = RefRecord(ref: ref, pid: pid, path: path, role: node.role, summary: node.summary, label: node.label)
            refs.append(RefEntry(record: record, element: element))
            childIndent += 1
            label = node.label
        }
        for (index, child) in node.children.enumerated() {
            visit(child, path: path + [index], indent: childIndent, depth: depth + 1, parentLabel: label)
        }
    }

    private func isWorthListing(_ node: UINode, parentLabel: String?) -> Bool {
        if node.role == "AXStaticText" { return node.label != nil && node.label != parentLabel }
        if Self.containerRoles.contains(node.role) { return node.label != nil }
        return true
    }

    private func describe(_ node: UINode) -> String {
        var parts = [node.kind]
        if let label = node.label { parts.append(quoted(label)) }
        if node.title != nil, let detail = node.detail, detail != node.title { parts.append("(\(detail))") }
        if node.role != "AXStaticText", let value = node.value, value != node.label { parts.append("= \(quoted(value))") }
        if node.value == nil, let placeholder = node.placeholder { parts.append("placeholder \(quoted(placeholder))") }
        if let center = node.center { parts.append("@\(screen.label(center))") }
        if node.isOn == true { parts.append("[on]") }
        if node.focused { parts.append("[focused]") }
        if node.selected { parts.append("[selected]") }
        if !node.enabled { parts.append("[disabled]") }
        return parts.joined(separator: " ")
    }
}

/// Remembers the elements behind the refs of the last `read_ui`. The MCP server keeps them in
/// memory; the file lets separate CLI calls find them again by path.
final class RefStore {
    private let file: URL
    private var records: [String: RefRecord] = [:]
    private var elements: [String: AXUIElement] = [:]

    init(file: URL = FileManager.default.temporaryDirectory.appending(path: "observee/refs.json")) {
        self.file = file
    }

    func replace(with entries: [RefEntry]) {
        records = Dictionary(entries.map { ($0.record.ref, $0.record) }, uniquingKeysWith: { _, last in last })
        elements = Dictionary(entries.map { ($0.record.ref, $0.element) }, uniquingKeysWith: { _, last in last })
        do {
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try JSONEncoder().encode(entries.map(\.record)).write(to: file, options: .atomic)
        } catch {
            log("Couldn't save refs: \(error.localizedDescription)")
        }
    }

    func resolve(_ raw: String) throws -> (element: AXUIElement, record: RefRecord) {
        let ref = Self.normalize(raw)
        if records.isEmpty, let data = try? Data(contentsOf: file),
           let saved = try? JSONDecoder().decode([RefRecord].self, from: data) {
            records = Dictionary(saved.map { ($0.ref, $0) }, uniquingKeysWith: { _, last in last })
        }
        guard let record = records[ref] else {
            throw ToolError("There's no ref \(raw). Call read_ui first and use a ref from its latest output.")
        }
        if let element = elements[ref], matches(element, record) { return (element, record) }
        if let element = find(record), matches(element, record) {
            elements[ref] = element
            return (element, record)
        }
        throw ToolError("\(ref) (\(record.summary)) is gone or has changed. Call read_ui again for fresh refs.")
    }

    static func normalize(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: CharacterSet(charactersIn: "[] ")).lowercased()
        return trimmed.hasPrefix("e") ? trimmed : "e\(trimmed)"
    }

    private func matches(_ element: AXUIElement, _ record: RefRecord) -> Bool {
        guard let node = AX.node(element) else { return false }
        return node.role == record.role && node.label == record.label
    }

    private func find(_ record: RefRecord) -> AXUIElement? {
        guard let windowIndex = record.path.first else { return nil }
        let windows = AX.elements(AX.application(record.pid), "AXWindows")
        guard windows.indices.contains(windowIndex) else { return nil }
        var element = windows[windowIndex]
        for index in record.path.dropFirst() {
            let children = AX.elements(element, "AXChildren")
            guard children.indices.contains(index) else { return nil }
            element = children[index]
        }
        return element
    }
}

func quoted(_ text: String, limit: Int = 300) -> String {
    let short = text.count > limit ? String(text.prefix(limit)) + "…" : text
    return "\"\(short)\""
}

extension String {
    var withoutAXPrefix: String {
        hasPrefix("AX") ? String(dropFirst(2)) : self
    }
}
