import ApplicationServices
import Foundation

let observeeVersion = "0.1.0"

public enum CLI {
    /// Runs `observee <command>` and returns the exit status.
    public static func main(_ arguments: [String]) -> Int32 {
        guard let command = arguments.first else {
            print(usage())
            return 0
        }
        switch command {
        case "-h", "--help", "help":
            print(usage())
            return 0
        case "-v", "--version", "version":
            print(observeeVersion)
            return 0
        case "mcp":
            MCPServer(toolbox: Toolbox(readOnly: arguments.contains("--read-only"))).run()
            return 0
        case "doctor":
            return doctor()
        default:
            return call(command, Array(arguments.dropFirst()))
        }
    }

    /// `observee click x=10 y=20` or `observee click '{"x": 10, "y": 20}'`.
    static func parse(_ arguments: [String]) throws -> JSON {
        if arguments.count == 1, let first = arguments.first, first.hasPrefix("{") {
            return try JSONDecoder().decode(JSON.self, from: Data(first.utf8))
        }
        var object: [String: JSON] = [:]
        for argument in arguments {
            guard let equals = argument.firstIndex(of: "="), equals != argument.startIndex else {
                throw ToolError("Expected key=value, got \"\(argument)\".")
            }
            let key = String(argument[..<equals])
            let value = String(argument[argument.index(after: equals)...])
            object[key] = parseValue(value)
        }
        return .object(object)
    }

    private static func parseValue(_ value: String) -> JSON {
        if value.hasPrefix("["), let json = try? JSONDecoder().decode(JSON.self, from: Data(value.utf8)) { return json }
        if value == "true" { return .bool(true) }
        if value == "false" { return .bool(false) }
        if let number = Int(value) { return .int(number) }
        if let number = Double(value) { return .double(number) }
        return .string(value)
    }

    private static func call(_ name: String, _ rawArguments: [String]) -> Int32 {
        let toolbox = Toolbox()
        guard toolbox.tools.contains(where: { $0.name == name }) else {
            printError("Unknown command \"\(name)\".\n\n\(usage())")
            return 2
        }
        let arguments: JSON
        do {
            arguments = try parse(rawArguments)
        } catch {
            printError(String(describing: error))
            return 2
        }
        let result = toolbox.call(name, arguments: arguments)
        for content in result.content {
            switch content {
            case .text(let text):
                result.isError ? printError(text) : print(text)
            case .image(let shot):
                do {
                    print("Image: \(try save(shot, name: name).path)")
                } catch {
                    printError("Couldn't save the image: \(error.localizedDescription)")
                    return 1
                }
            }
        }
        return result.isError ? 1 : 0
    }

    private static func save(_ shot: Shot, name: String) throws -> URL {
        let directory = FileManager.default.temporaryDirectory.appending(path: "observee", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let formatter = DateFormatter()
        formatter.dateFormat = "yyyyMMdd-HHmmss-SSS"
        let file = directory.appending(path: "\(name)-\(formatter.string(from: Date())).jpg")
        try shot.data.write(to: file)
        return file
    }

    /// Checks both permissions, asks macOS to show its prompts for missing ones, and says what to do.
    private static func doctor() -> Int32 {
        let host = Permissions.hostApp
        print("observee \(observeeVersion)")
        print("Permissions go to the app that runs it: \(host)\n")

        let screenRecording = CGPreflightScreenCaptureAccess()
        if !screenRecording { CGRequestScreenCaptureAccess() }
        let accessibility = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)

        if screenRecording {
            print("✓ Screen Recording (screenshots, window titles)")
        } else {
            print("✗ Screen Recording (screenshots, window titles)")
            print("  System Settings → Privacy & Security → Screen & System Audio Recording → turn on \(host)")
        }
        if accessibility {
            print("✓ Accessibility (read_ui, click, type, keys)")
        } else {
            print("✗ Accessibility (read_ui, click, type, keys)")
            print("  System Settings → Privacy & Security → Accessibility → turn on \(host)")
        }
        if !screenRecording || !accessibility {
            print("  Then quit and reopen \(host).")
        }

        print("")
        for display in Screen.current().displays {
            let main = display.isMain ? " (main)" : ""
            print("Display \(display.number)\(main): \(format(display.bounds.width))×\(format(display.bounds.height)) points, screenshots \(display.imageWidth)×\(display.imageHeight)")
        }

        print("")
        do {
            let file = try Policy.writeDefaultConfig()
            let policy = Policy.load(from: file)
            print("Config: \(file.path)")
            print("Blocked apps: \(policy.blockedApps.isEmpty ? "none" : policy.blockedApps.joined(separator: ", "))")
            print("Action log: \(policy.auditLog ? AuditLog.file.path : "off")")
        } catch {
            print("Couldn't create the config file: \(error.localizedDescription)")
        }
        return screenRecording && accessibility ? 0 : 1
    }

    static func usage() -> String {
        let tools = Toolbox().tools.map { tool in
            let parameters = tool.properties.objectKeys.sorted().map { key in
                tool.required.contains(key) ? key : "[\(key)]"
            }
            return "  \(tool.name.padding(toLength: 13, withPad: " ", startingAt: 0)) \(parameters.joined(separator: " "))"
        }
        return """
            observee \(observeeVersion): lets AI agents see and use your Mac.

            Usage:
              observee mcp [--read-only]   Run as an MCP server over stdio (for Claude Code and others)
              observee doctor              Check permissions and displays
              observee <tool> key=value…   Run one tool; images are saved and their path printed

            Tools:
            \(tools.joined(separator: "\n"))

            Examples:
              observee screenshot
              observee read_ui app=Safari
              observee click ref=e12
              observee type_text text="hello" submit=true
              observee press_key keys="cmd+l"

            Add to Claude Code:
              claude mcp add observee --scope user -- \(CommandLine.arguments[0]) mcp
            """
    }

    private static func printError(_ text: String) {
        FileHandle.standardError.write(Data((text + "\n").utf8))
    }
}

extension JSON {
    var objectKeys: [String] {
        if case .object(let object) = self { return Array(object.keys) }
        return []
    }
}
