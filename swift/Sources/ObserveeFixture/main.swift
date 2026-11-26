import AppKit

/// Counts clicks, but like iPhone Mirroring only while its app is in front: AppKit drops a click
/// on a background window for views that don't accept the first mouse click.
final class TapArea: NSView {
    private let label = NSTextField(labelWithString: "Taps: 0")
    private var taps = 0

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.backgroundColor = NSColor.quaternaryLabelColor.cgColor
        label.translatesAutoresizingMaskIntoConstraints = false
        addSubview(label)
        NSLayoutConstraint.activate([
            label.centerXAnchor.constraint(equalTo: centerXAnchor),
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
            widthAnchor.constraint(equalToConstant: 220),
            heightAnchor.constraint(equalToConstant: 36),
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    /// Clicks on the label count as clicks on the area.
    override func hitTest(_ point: NSPoint) -> NSView? {
        frame.contains(point) ? self : nil
    }

    override func mouseDown(with event: NSEvent) {
        taps += 1
        label.stringValue = "Taps: \(taps)"
    }
}

/// A small app with known controls, for checking observee end to end (scripts/e2e.sh).
@MainActor
final class Fixture: NSObject, NSApplicationDelegate, NSTextFieldDelegate {
    private var window: NSWindow!
    private let counter = NSTextField(labelWithString: "Pressed 0 times")
    private let echo = NSTextField(labelWithString: "You typed: nothing")
    private let field = NSTextField()
    private let checkbox = NSButton(checkboxWithTitle: "Remember me", target: nil, action: nil)
    private var presses = 0

    func applicationDidFinishLaunching(_ notification: Notification) {
        // A standard Edit menu, so shortcuts like ⌘A work, including from the background.
        let menu = NSMenu()
        let appItem = NSMenuItem()
        appItem.submenu = NSMenu()
        appItem.submenu!.addItem(withTitle: "Quit", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        let editItem = NSMenuItem()
        let edit = NSMenu(title: "Edit")
        edit.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = edit
        menu.addItem(appItem)
        menu.addItem(editItem)
        NSApp.mainMenu = menu

        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 520, height: 470),
            styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false
        )
        window.title = "observee fixture"

        let heading = NSTextField(labelWithString: "Welcome to the observee fixture")
        heading.font = .systemFont(ofSize: 20, weight: .semibold)
        let button = NSButton(title: "Press me", target: self, action: #selector(press))
        field.placeholderString = "Type here"
        field.delegate = self

        let lines = NSTextView()
        lines.isEditable = false
        lines.string = (1...60).map { "Line \($0) of the scrolling list" }.joined(separator: "\n")
        let scroll = NSScrollView()
        scroll.documentView = lines
        scroll.hasVerticalScroller = true
        lines.autoresizingMask = [.width]
        scroll.heightAnchor.constraint(equalToConstant: 140).isActive = true

        let stack = NSStackView(views: [heading, button, counter, field, echo, checkbox, TapArea(), scroll])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.edgeInsets = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
        stack.translatesAutoresizingMaskIntoConstraints = false
        window.contentView = NSView()
        window.contentView!.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: window.contentView!.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: window.contentView!.trailingAnchor),
            stack.topAnchor.constraint(equalTo: window.contentView!.topAnchor),
            field.widthAnchor.constraint(equalToConstant: 300),
            scroll.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -40),
        ])
        lines.frame = NSRect(x: 0, y: 0, width: 460, height: 140)

        // --screen N puts the window on that display (1 is the main one), e.g. one not covered by
        // a full-screen app. --background shows it without taking focus from the user's app.
        let arguments = CommandLine.arguments
        if let flag = arguments.firstIndex(of: "--screen"), flag + 1 < arguments.count,
           let number = Int(arguments[flag + 1]), (1...NSScreen.screens.count).contains(number) {
            let area = NSScreen.screens[number - 1].visibleFrame
            window.setFrameOrigin(NSPoint(x: area.midX - window.frame.width / 2, y: area.midY - window.frame.height / 2))
        } else {
            window.center()
        }
        if arguments.contains("--background") {
            window.orderFrontRegardless()
        } else {
            window.makeKeyAndOrderFront(nil)
            NSApp.activate()
        }
    }

    @objc private func press() {
        presses += 1
        counter.stringValue = "Pressed \(presses) \(presses == 1 ? "time" : "times")"
    }

    func controlTextDidChange(_ notification: Notification) {
        echo.stringValue = "You typed: \(field.stringValue)"
    }
}

let app = NSApplication.shared
let delegate = Fixture()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
