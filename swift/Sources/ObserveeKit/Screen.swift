import AppKit
import CoreGraphics

/// One display, and the mapping between its screen points and the pixels of its screenshot.
/// Every x, y the agent sees or sends is in screenshot pixels, so this is the only conversion.
struct Display: Sendable, Equatable {
    /// 1 is the main display.
    let number: Int
    /// In global points, with the origin at the main display's top-left corner.
    let bounds: CGRect
    /// The longest screenshot edge in pixels. Models see larger images downscaled, which would
    /// break the mapping, so screenshots are never larger than this.
    let maxEdge: Double

    var isMain: Bool { number == 1 }
    var scale: Double { min(1, maxEdge / max(bounds.width, bounds.height)) }
    var imageWidth: Int { Int((bounds.width * scale).rounded()) }
    var imageHeight: Int { Int((bounds.height * scale).rounded()) }

    func toImage(_ point: CGPoint) -> CGPoint {
        CGPoint(x: ((point.x - bounds.minX) * scale).rounded(), y: ((point.y - bounds.minY) * scale).rounded())
    }

    func toImage(_ rect: CGRect) -> CGRect {
        let origin = toImage(rect.origin)
        return CGRect(x: origin.x, y: origin.y, width: (rect.width * scale).rounded(), height: (rect.height * scale).rounded())
    }

    func toScreen(x: Double, y: Double) -> CGPoint {
        CGPoint(x: bounds.minX + x / scale, y: bounds.minY + y / scale)
    }

    func toScreen(_ rect: CGRect) -> CGRect {
        let origin = toScreen(x: rect.minX, y: rect.minY)
        return CGRect(x: origin.x, y: origin.y, width: rect.width / scale, height: rect.height / scale)
    }
}

/// The displays at one moment, read once per tool call.
struct Screen: Sendable {
    static let defaultMaxEdge = 1568.0

    let displays: [Display]

    init(displays: [Display]) {
        self.displays = displays
    }

    static func current() -> Screen {
        var count: UInt32 = 0
        guard CGGetActiveDisplayList(0, nil, &count) == .success, count > 0 else { return Screen(displays: []) }
        var ids = [CGDirectDisplayID](repeating: 0, count: Int(count))
        guard CGGetActiveDisplayList(count, &ids, &count) == .success else { return Screen(displays: []) }
        let main = CGMainDisplayID()
        // A mirror shows the same pixels as another display, so it isn't a place to click.
        let ordered = ids.prefix(Int(count))
            .filter { CGDisplayMirrorsDisplay($0) == kCGNullDirectDisplay }
            .sorted { a, b in
                if (a == main) != (b == main) { return a == main }
                let first = CGDisplayBounds(a), second = CGDisplayBounds(b)
                return (first.minX, first.minY) < (second.minX, second.minY)
            }
        let edge = maxEdge
        return Screen(displays: ordered.enumerated().map {
            Display(number: $0.offset + 1, bounds: CGDisplayBounds($0.element), maxEdge: edge)
        })
    }

    /// `OBSERVEE_MAX_EDGE` overrides the screenshot size, for models that see larger images.
    static var maxEdge: Double {
        let value = ProcessInfo.processInfo.environment["OBSERVEE_MAX_EDGE"].flatMap(Double.init)
        return max(256, value ?? defaultMaxEdge)
    }

    func display(_ number: Int?) throws -> Display {
        let number = number ?? 1
        guard let display = displays.first(where: { $0.number == number }) else {
            throw ToolError("There's no display \(number). This Mac has \(displays.count) (see list_windows).")
        }
        return display
    }

    /// The display a point is on, or the nearest one for points just off screen.
    func display(containing point: CGPoint) -> Display? {
        if let display = displays.first(where: { $0.bounds.contains(point) }) { return display }
        return displays.min { distance(point, $0.bounds) < distance(point, $1.bounds) }
    }

    /// Converts an agent's x, y on a display's screenshot to a global screen point.
    func point(x: Double, y: Double, display number: Int?) throws -> CGPoint {
        let display = try display(number)
        guard (0...Double(display.imageWidth)).contains(x), (0...Double(display.imageHeight)).contains(y) else {
            throw ToolError("""
                (\(format(x)), \(format(y))) is outside display \(display.number), whose screenshot is \
                \(display.imageWidth)×\(display.imageHeight).
                """)
        }
        return display.toScreen(x: x, y: y)
    }

    /// "(x, y)" in screenshot pixels, plus the display number when it isn't the main one.
    func label(_ point: CGPoint) -> String {
        guard let display = display(containing: point) else { return "(\(format(point.x)), \(format(point.y)))" }
        let image = display.toImage(point)
        return "(\(format(image.x)), \(format(image.y))\(suffix(display)))"
    }

    func label(_ rect: CGRect) -> String {
        guard let display = display(containing: CGPoint(x: rect.midX, y: rect.midY)) else {
            return "(\(format(rect.minX)), \(format(rect.minY)), \(format(rect.width)), \(format(rect.height)))"
        }
        let image = display.toImage(rect)
        return "(\(format(image.minX)), \(format(image.minY)), \(format(image.width)), \(format(image.height))\(suffix(display)))"
    }

    private func suffix(_ display: Display) -> String {
        display.isMain ? "" : ", display \(display.number)"
    }

    private func distance(_ point: CGPoint, _ rect: CGRect) -> Double {
        let dx = max(rect.minX - point.x, 0, point.x - rect.maxX)
        let dy = max(rect.minY - point.y, 0, point.y - rect.maxY)
        return dx * dx + dy * dy
    }
}

func format(_ value: Double) -> String {
    value.rounded() == value ? String(Int(value)) : String(format: "%.1f", value)
}

struct WindowInfo: Sendable {
    let id: CGWindowID
    let pid: pid_t
    let app: String
    /// Empty when Screen Recording is off, because macOS hides other apps' window titles then.
    let title: String
    let bounds: CGRect
}

enum Windows {
    /// App windows that are on screen, front to back.
    static func visible() -> [WindowInfo] {
        let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        guard let list = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else { return [] }
        let ownPID = getpid()
        return list.compactMap { info in
            guard (info[kCGWindowLayer as String] as? Int) == 0,
                  let id = info[kCGWindowNumber as String] as? CGWindowID,
                  let pid = info[kCGWindowOwnerPID as String] as? pid_t, pid != ownPID,
                  let boundsInfo = info[kCGWindowBounds as String] as? NSDictionary,
                  let bounds = CGRect(dictionaryRepresentation: boundsInfo),
                  bounds.width >= 40, bounds.height >= 40,
                  (info[kCGWindowAlpha as String] as? Double ?? 1) > 0
            else { return nil }
            let app = info[kCGWindowOwnerName as String] as? String ?? Apps.name(of: pid)
            return WindowInfo(id: id, pid: pid, app: app, title: info[kCGWindowName as String] as? String ?? "", bounds: bounds)
        }
    }
}

struct AppRef: Sendable, Equatable {
    let pid: pid_t
    let name: String
}

enum Apps {
    static func name(of pid: pid_t) -> String {
        NSRunningApplication(processIdentifier: pid)?.localizedName ?? "pid \(pid)"
    }

    /// Asks Accessibility when it's allowed, because AppKit's own answer can be stale in a process
    /// without a running event loop. Otherwise it's the owner of the frontmost window.
    static func frontmost() -> AppRef? {
        if AXIsProcessTrusted(), let pid = AX.focusedApplicationPID() {
            return AppRef(pid: pid, name: name(of: pid))
        }
        return Windows.visible().first.map { AppRef(pid: $0.pid, name: $0.app) }
    }

    static func find(_ query: String) throws -> AppRef {
        let windowed = Windows.visible().map { AppRef(pid: $0.pid, name: $0.app) }
        let running = NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular }
            .compactMap { app in app.localizedName.map { AppRef(pid: app.processIdentifier, name: $0) } }
        if let match = bestMatch(query, in: windowed + running, name: \.name) { return match }
        throw ToolError("No running app matches \"\(query)\". Use open to launch it, or list_windows to see what's running.")
    }

    /// Exact name first, then a prefix, then anywhere in the name, ignoring case.
    static func bestMatch<T>(_ query: String, in items: [T], name: (T) -> String) -> T? {
        let query = query.lowercased()
        return items.first { name($0).lowercased() == query }
            ?? items.first { name($0).lowercased().hasPrefix(query) }
            ?? items.first { name($0).lowercased().contains(query) }
    }

    /// Keystrokes go to the frontmost app, so typing into another app brings it forward first.
    static func activate(_ app: AppRef) throws {
        if frontmost()?.pid == app.pid { return }
        AXUIElementSetAttributeValue(AX.application(app.pid), "AXFrontmost" as CFString, kCFBooleanTrue)
        if waitUntilFrontmost(app.pid) { return }
        if let url = NSRunningApplication(processIdentifier: app.pid)?.bundleURL {
            _ = try? Shell.run("/usr/bin/open", ["-a", url.path])
            if waitUntilFrontmost(app.pid) { return }
        }
        throw ToolError("Couldn't bring \(app.name) to the front.")
    }

    static func waitUntilFrontmost(_ pid: pid_t, milliseconds: Int = 1500) -> Bool {
        for _ in 0..<(milliseconds / 50) {
            if frontmost()?.pid == pid { return true }
            sleep(milliseconds: 50)
        }
        return frontmost()?.pid == pid
    }
}
