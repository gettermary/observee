import CoreGraphics
import Foundation

/// Mouse and keyboard events, posted the way real hardware input is. macOS drops them silently
/// unless the host app has Accessibility permission, so callers check that first.
enum Input {
    static func move(to point: CGPoint) {
        post(CGEvent(mouseEventSource: source(), mouseType: .mouseMoved, mouseCursorPosition: point, mouseButton: .left))
    }

    static func click(at point: CGPoint, button: CGMouseButton = .left, count: Int = 1) {
        let (down, up): (CGEventType, CGEventType) = switch button {
        case .right: (.rightMouseDown, .rightMouseUp)
        case .center: (.otherMouseDown, .otherMouseUp)
        default: (.leftMouseDown, .leftMouseUp)
        }
        // Moving first lets hover effects and tooltips catch up, like a real pointer.
        move(to: point)
        sleep(milliseconds: 40)
        for clickState in 1...max(1, count) {
            for type in [down, up] {
                let event = CGEvent(mouseEventSource: source(), mouseType: type, mouseCursorPosition: point, mouseButton: button)
                event?.setIntegerValueField(.mouseEventClickState, value: Int64(clickState))
                post(event)
            }
            sleep(milliseconds: 30)
        }
    }

    static func drag(from start: CGPoint, to end: CGPoint) {
        move(to: start)
        sleep(milliseconds: 40)
        post(CGEvent(mouseEventSource: source(), mouseType: .leftMouseDown, mouseCursorPosition: start, mouseButton: .left))
        let steps = 20
        for step in 1...steps {
            let t = Double(step) / Double(steps)
            let point = CGPoint(x: start.x + (end.x - start.x) * t, y: start.y + (end.y - start.y) * t)
            post(CGEvent(mouseEventSource: source(), mouseType: .leftMouseDragged, mouseCursorPosition: point, mouseButton: .left))
            sleep(milliseconds: 15)
        }
        post(CGEvent(mouseEventSource: source(), mouseType: .leftMouseUp, mouseCursorPosition: end, mouseButton: .left))
    }

    /// Scrolls whatever is under `point`. Each step is one wheel notch of about 60 points.
    static func scroll(at point: CGPoint, direction: ScrollDirection, steps: Int) {
        move(to: point)
        sleep(milliseconds: 40)
        let distance: Int32 = 60
        let (vertical, horizontal): (Int32, Int32) = switch direction {
        case .up: (distance, 0)
        case .down: (-distance, 0)
        case .left: (0, distance)
        case .right: (0, -distance)
        }
        for _ in 0..<max(1, steps) {
            post(CGEvent(
                scrollWheelEvent2Source: source(), units: .pixel,
                wheelCount: 2, wheel1: vertical, wheel2: horizontal, wheel3: 0
            ))
            sleep(milliseconds: 16)
        }
    }

    /// Types text as Unicode, so it works with any keyboard layout. Newlines and tabs are sent as
    /// the Return and Tab keys, which apps treat differently from the characters.
    static func type(_ text: String) {
        for character in text {
            switch character {
            case "\n", "\r\n": press(Keys.code("return")!, flags: [])
            case "\t": press(Keys.code("tab")!, flags: [])
            default:
                let units = Array(String(character).utf16)
                for isDown in [true, false] {
                    let event = CGEvent(keyboardEventSource: source(), virtualKey: 0, keyDown: isDown)
                    event?.flags = []
                    event?.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
                    post(event)
                }
            }
            sleep(milliseconds: 8)
        }
    }

    static func press(_ code: CGKeyCode, flags: CGEventFlags) {
        for isDown in [true, false] {
            let event = CGEvent(keyboardEventSource: source(), virtualKey: code, keyDown: isDown)
            event?.flags = flags
            post(event)
        }
        sleep(milliseconds: 20)
    }

    static var mouseLocation: CGPoint {
        CGEvent(source: nil)?.location ?? .zero
    }

    private static func source() -> CGEventSource? {
        CGEventSource(stateID: .hidSystemState)
    }

    private static func post(_ event: CGEvent?) {
        event?.post(tap: .cghidEventTap)
    }
}

enum ScrollDirection: String, CaseIterable {
    case up, down, left, right
}

/// Key names for `press_key`: "cmd+shift+t", "enter", "f5", "cmd+a delete".
enum Keys {
    struct Combo: Equatable {
        let code: CGKeyCode
        let flags: CGEventFlags
    }

    static func parse(_ keys: String) throws -> [Combo] {
        let combos = keys.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !combos.isEmpty else { throw ToolError("No keys given. Example: \"cmd+t\" or \"enter\".") }
        return try combos.map(parseCombo)
    }

    static func code(_ name: String) -> CGKeyCode? {
        codes[name.lowercased()]
    }

    private static func parseCombo(_ combo: String) throws -> Combo {
        var flags: CGEventFlags = []
        var key: CGKeyCode?
        // "cmd+=" splits cleanly; a trailing "+" means the plus key itself, which is shift and "=".
        var parts = combo.split(separator: "+", omittingEmptySubsequences: true).map { $0.lowercased() }
        if combo.hasSuffix("++") || combo == "+" {
            parts.append("=")
            flags.insert(.maskShift)
        }
        for part in parts {
            if let modifier = modifiers[part] {
                flags.insert(modifier)
            } else if let code = codes[part] {
                guard key == nil else { throw ToolError("\"\(combo)\" has two keys. Use spaces between separate presses, e.g. \"cmd+a delete\".") }
                key = code
            } else {
                throw ToolError("Unknown key \"\(part)\" in \"\(combo)\". Use names like a, 1, enter, esc, tab, space, delete, up, f5, cmd, shift, alt, ctrl.")
            }
        }
        guard let key else { throw ToolError("\"\(combo)\" has modifiers but no key.") }
        return Combo(code: key, flags: flags)
    }

    private static let modifiers: [String: CGEventFlags] = [
        "cmd": .maskCommand, "command": .maskCommand, "meta": .maskCommand, "super": .maskCommand, "⌘": .maskCommand,
        "shift": .maskShift, "⇧": .maskShift,
        "alt": .maskAlternate, "option": .maskAlternate, "opt": .maskAlternate, "⌥": .maskAlternate,
        "ctrl": .maskControl, "control": .maskControl, "⌃": .maskControl,
        "fn": .maskSecondaryFn,
    ]

    /// Virtual key codes from the US layout (Carbon's kVK_* constants).
    private static let codes: [String: CGKeyCode] = [
        "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9, "b": 11, "q": 12,
        "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "o": 31, "u": 32, "i": 34, "p": 35, "l": 37, "j": 38,
        "k": 40, "n": 45, "m": 46,
        "1": 18, "2": 19, "3": 20, "4": 21, "5": 23, "6": 22, "7": 26, "8": 28, "9": 25, "0": 29,
        "=": 24, "equal": 24, "-": 27, "minus": 27, "]": 30, "rightbracket": 30, "[": 33, "leftbracket": 33,
        "'": 39, "quote": 39, ";": 41, "semicolon": 41, "\\": 42, "backslash": 42, ",": 43, "comma": 43,
        "/": 44, "slash": 44, ".": 47, "period": 47, "`": 50, "grave": 50,
        "return": 36, "enter": 36, "tab": 48, "space": 49, "delete": 51, "backspace": 51,
        "escape": 53, "esc": 53, "forwarddelete": 117, "home": 115, "end": 119,
        "pageup": 116, "pgup": 116, "pagedown": 121, "pgdn": 121,
        "left": 123, "right": 124, "down": 125, "up": 126,
        "arrowleft": 123, "arrowright": 124, "arrowdown": 125, "arrowup": 126,
        "f1": 122, "f2": 120, "f3": 99, "f4": 118, "f5": 96, "f6": 97, "f7": 98, "f8": 100,
        "f9": 101, "f10": 109, "f11": 103, "f12": 111,
    ]
}
