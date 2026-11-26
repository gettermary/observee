import ApplicationServices
import CoreGraphics

/// Something on screen that matched a text search.
struct Candidate {
    enum Source { case accessibility, ocr }

    let summary: String
    /// In global screen points.
    let center: CGPoint
    let source: Source
    let exact: Bool
    /// Set when Accessibility found it, so it can be pressed without moving the mouse.
    let element: AXUIElement?
    let role: String?
}

/// Finds text on screen the cheap and exact way first (Accessibility), then in pixels (OCR) for
/// apps that Accessibility can't read.
enum Locator {
    static func find(_ text: String, app: AppRef?, policy: Policy, screen: Screen) throws -> [Candidate] {
        let canRead = AXIsProcessTrusted()
        let canSee = CGPreflightScreenCaptureAccess()
        guard canRead || canSee else {
            throw ToolError("""
                Finding text needs Accessibility or Screen Recording, and both are off for \(Permissions.hostApp). \
                Run `observee doctor` for how to turn them on.
                """)
        }

        if canRead, let target = app ?? Apps.frontmost(), !policy.isBlocked(pid: target.pid, name: target.name) {
            let found = UITree.search(text, in: target).compactMap { match -> Candidate? in
                guard let center = match.node.center else { return nil }
                return Candidate(
                    summary: match.node.summary, center: center, source: .accessibility,
                    exact: match.exact, element: match.element, role: match.node.role
                )
            }
            if !found.isEmpty { return rank(found) }
        }

        guard canSee else { return [] }
        let blocked = policy.blockedWindows()
        let captures: [Capture]
        if let app {
            guard let window = Windows.visible().first(where: { $0.pid == app.pid }) else { return [] }
            captures = [try Capture.window(window)]
        } else {
            captures = try screen.displays.map { try Capture.screen($0.bounds).redacting(blocked.map(\.bounds)) }
        }
        let found = try captures.flatMap { try OCR.recognize($0, matching: text) }.map { match in
            Candidate(
                summary: "text \(quoted(match.line, limit: 80))", center: match.center, source: .ocr,
                exact: TextQuery.isExact(text, match.line), element: nil, role: nil
            )
        }
        return rank(found)
    }

    /// Whole-text matches first, then things that can be pressed, otherwise screen order.
    static func rank(_ candidates: [Candidate]) -> [Candidate] {
        candidates.enumerated().sorted { a, b in
            if a.element.exact != b.element.exact { return a.element.exact }
            let pressA = a.element.role.map(isPressable) ?? false
            let pressB = b.element.role.map(isPressable) ?? false
            if pressA != pressB { return pressA }
            return a.offset < b.offset
        }.map(\.element)
    }

    /// Roles whose AXPress is a real click. Others (text, groups) may claim AXPress but ignore it.
    static func isPressable(_ role: String) -> Bool {
        pressableRoles.contains(role)
    }

    private static let pressableRoles: Set = [
        "AXButton", "AXLink", "AXMenuItem", "AXMenuBarItem", "AXCheckBox", "AXRadioButton", "AXPopUpButton",
        "AXMenuButton", "AXDisclosureTriangle", "AXTab", "AXSwitch", "AXToggle", "AXComboBox", "AXDockItem",
    ]
}
