import AppKit
import ApplicationServices

struct ToolError: Error, CustomStringConvertible {
    let description: String

    init(_ description: String) {
        self.description = description
    }
}

/// macOS grants Screen Recording and Accessibility to the app that launched us (the terminal
/// running Claude Code), not to this binary, so the messages name that app.
enum Permissions {
    nonisolated(unsafe) private static var askedForAccessibility = false

    static func requireScreenRecording() throws {
        if CGPreflightScreenCaptureAccess() { return }
        CGRequestScreenCaptureAccess()
        throw ToolError("""
            Screen Recording is off for \(hostApp). Turn it on in System Settings → Privacy & Security → \
            Screen & System Audio Recording, then quit and reopen \(hostApp).
            """)
    }

    static func requireAccessibility() throws {
        // The literal is kAXTrustedCheckOptionPrompt, which Swift 6 won't read as a global.
        let prompt = !askedForAccessibility
        askedForAccessibility = true
        if AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": prompt] as CFDictionary) { return }
        throw ToolError("""
            Accessibility is off for \(hostApp), so observee can't read app interfaces or click and type. \
            Turn it on in System Settings → Privacy & Security → Accessibility, then quit and reopen \(hostApp).
            """)
    }

    static var hostApp: String {
        let environment = ProcessInfo.processInfo.environment
        if let bundleID = environment["__CFBundleIdentifier"],
           let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) {
            return url.deletingPathExtension().lastPathComponent
        }
        return environment["TERM_PROGRAM"] ?? "the app running Claude Code"
    }
}

enum Shell {
    /// Runs a program and returns its exit status and combined output. Its stdin is /dev/null so it
    /// can't read the MCP messages on ours.
    @discardableResult
    static func run(_ path: String, _ arguments: [String]) throws -> (status: Int32, output: String) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: path)
        process.arguments = arguments
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        process.standardInput = FileHandle.nullDevice
        try process.run()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        let output = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        return (process.terminationStatus, output)
    }
}

func sleep(milliseconds: Int) {
    usleep(useconds_t(max(0, milliseconds)) * 1000)
}

/// Diagnostics go to stderr, because stdout carries MCP messages.
func log(_ message: String) {
    FileHandle.standardError.write(Data("observee: \(message)\n".utf8))
}
