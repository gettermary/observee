import AppKit

/// The user's rules, from `~/.config/observee/config.json`. It's read on every tool call, so edits
/// apply right away.
struct Policy: Sendable {
    static let defaultBlockedApps = [
        "1Password", "1Password 7", "Bitwarden", "Dashlane", "LastPass", "Keeper Password Manager",
        "Enpass", "Proton Pass", "Passwords", "Keychain Access",
    ]

    /// App names or bundle IDs. observee won't read, act in, or show these apps; their windows are
    /// blacked out in screenshots.
    var blockedApps: [String]
    /// Writes every action to `~/Library/Logs/observee/actions.jsonl`.
    var auditLog: Bool

    init(blockedApps: [String] = Policy.defaultBlockedApps, auditLog: Bool = true) {
        self.blockedApps = blockedApps
        self.auditLog = auditLog
    }

    static var configFile: URL {
        let environment = ProcessInfo.processInfo.environment
        let base = environment["XDG_CONFIG_HOME"].map { URL(fileURLWithPath: $0) }
            ?? FileManager.default.homeDirectoryForCurrentUser.appending(path: ".config")
        return base.appending(path: "observee/config.json")
    }

    /// The defaults when there's no config file. A file with a mistake is reported, and the
    /// defaults are used rather than nothing being blocked.
    static func load(from file: URL = configFile) -> Policy {
        guard let data = try? Data(contentsOf: file) else { return Policy() }
        do {
            return try parse(data)
        } catch {
            log("Ignoring \(file.path) because it isn't valid: \(error.localizedDescription)")
            return Policy()
        }
    }

    static func parse(_ data: Data) throws -> Policy {
        struct File: Decodable {
            var blockedApps: [String]?
            var auditLog: Bool?
        }
        let decoder = JSONDecoder()
        decoder.allowsJSON5 = true
        let file = try decoder.decode(File.self, from: data)
        return Policy(blockedApps: file.blockedApps ?? defaultBlockedApps, auditLog: file.auditLog ?? true)
    }

    /// Writes a commented config with the defaults, if there's none yet. Returns the file.
    @discardableResult
    static func writeDefaultConfig(to file: URL = configFile) throws -> URL {
        guard !FileManager.default.fileExists(atPath: file.path) else { return file }
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let apps = defaultBlockedApps.map { "\"\($0)\"" }.joined(separator: ", ")
        let text = """
            // observee settings. JSON with comments; changes apply on the next tool call.
            {
              // Apps observee never reads, acts in, or shows (windows are blacked out in screenshots).
              // Use the app's name as shown in the menu bar, or its bundle ID.
              "blockedApps": [\(apps)],

              // Log every action to ~/Library/Logs/observee/actions.jsonl. Typed text is logged as a
              // length only.
              "auditLog": true
            }

            """
        try text.write(to: file, atomically: true, encoding: .utf8)
        return file
    }

    func isBlocked(names: [String], bundleID: String?) -> Bool {
        blockedApps.contains { blocked in
            names.contains { blocked.caseInsensitiveCompare($0) == .orderedSame }
                || bundleID.map { blocked.caseInsensitiveCompare($0) == .orderedSame } == true
        }
    }

    /// Checks the window-owner name, the app's own name and its bundle ID.
    func isBlocked(pid: pid_t, name: String? = nil) -> Bool {
        let app = NSRunningApplication(processIdentifier: pid)
        return isBlocked(names: [name, app?.localizedName].compactMap { $0 }, bundleID: app?.bundleIdentifier)
    }

    func check(_ app: AppRef?) throws {
        guard let app, isBlocked(pid: app.pid, name: app.name) else { return }
        throw ToolError("observee won't touch \(app.name): it's in blockedApps in \(Self.configFile.path).")
    }

    /// The app whose window is on top at a screen point.
    func check(point: CGPoint) throws {
        guard let window = Windows.visible().first(where: { $0.bounds.contains(point) }) else { return }
        try check(AppRef(pid: window.pid, name: window.app))
    }

    func blockedWindows(_ windows: [WindowInfo] = Windows.visible()) -> [WindowInfo] {
        windows.filter { isBlocked(pid: $0.pid, name: $0.app) }
    }
}

/// One JSON line per action, so you can see afterwards what an agent did.
enum AuditLog {
    static var file: URL {
        FileManager.default.homeDirectoryForCurrentUser.appending(path: "Library/Logs/observee/actions.jsonl")
    }

    private static let maxBytes = 5_000_000

    static func record(tool: String, arguments: JSON, result: ToolResult, to file: URL = file) {
        var safe = arguments
        if case .object(var object) = arguments, let text = object["text"]?.string, tool == "type_text" {
            object["text"] = .string("<\(text.count) characters>")
            safe = .object(object)
        }
        let summary = result.content.compactMap { content -> String? in
            if case .text(let text) = content { return String(text.prefix(300)) }
            return nil
        }.joined(separator: " ")
        let entry: JSON = [
            "time": .string(ISO8601DateFormatter().string(from: Date())),
            "tool": .string(tool),
            "arguments": safe,
            "ok": .bool(!result.isError),
            "result": .string(summary),
        ]
        do {
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            if let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, size > maxBytes {
                let old = file.deletingPathExtension().appendingPathExtension("1.jsonl")
                try? FileManager.default.removeItem(at: old)
                try FileManager.default.moveItem(at: file, to: old)
            }
            var line = try entry.encoded()
            line.append(0x0A)
            if let handle = try? FileHandle(forWritingTo: file) {
                defer { try? handle.close() }
                try handle.seekToEnd()
                try handle.write(contentsOf: line)
            } else {
                try line.write(to: file)
            }
        } catch {
            log("Couldn't write the audit log: \(error.localizedDescription)")
        }
    }
}
