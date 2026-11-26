import AppKit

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
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 520, height: 420),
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

        let stack = NSStackView(views: [heading, button, counter, field, echo, checkbox, scroll])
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

        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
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
