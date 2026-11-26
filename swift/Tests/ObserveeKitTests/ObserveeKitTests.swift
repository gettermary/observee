import CoreGraphics
import Foundation
import Testing
@testable import ObserveeKit

@Suite struct DisplayTests {
    let laptop = Display(number: 1, bounds: CGRect(x: 0, y: 0, width: 1512, height: 982), maxEdge: 1568)
    let monitor = Display(number: 2, bounds: CGRect(x: 1512, y: -200, width: 1920, height: 1080), maxEdge: 1568)

    @Test func smallDisplayIsOnePixelPerPoint() {
        #expect(laptop.scale == 1)
        #expect(laptop.imageWidth == 1512)
        #expect(laptop.imageHeight == 982)
    }

    @Test func largeDisplayIsScaledToTheMaxEdge() {
        #expect(monitor.imageWidth == 1568)
        #expect(monitor.imageHeight == 882)
    }

    @Test func pointsRoundTripThroughScreenshotPixels() {
        let screen = monitor.toScreen(x: 784, y: 441)
        #expect(abs(screen.x - (1512 + 960)) < 0.001)
        #expect(abs(screen.y - (-200 + 540)) < 0.001)
        #expect(monitor.toImage(screen) == CGPoint(x: 784, y: 441))
    }

    @Test func labelsNameTheDisplayOnlyWhenItIsNotMain() {
        let screen = Screen(displays: [laptop, monitor])
        #expect(screen.label(CGPoint(x: 100, y: 50)) == "(100, 50)")
        #expect(screen.label(CGPoint(x: 1512 + 960, y: 340)) == "(784, 441, display 2)")
    }

    @Test func pointsOutsideTheScreenshotAreRejected() throws {
        let screen = Screen(displays: [laptop, monitor])
        #expect(throws: ToolError.self) { try screen.point(x: 1600, y: 10, display: 1) }
        #expect(throws: ToolError.self) { try screen.point(x: 10, y: 10, display: 3) }
        let point = try screen.point(x: 1568, y: 0, display: 2)
        #expect(abs(point.x - 3432) < 0.001)
    }
}

@Suite struct KeyTests {
    @Test func parsesShortcuts() throws {
        let combos = try Keys.parse("cmd+shift+t")
        #expect(combos == [Keys.Combo(code: 17, flags: [.maskCommand, .maskShift])])
    }

    @Test func parsesSequencesAndNames() throws {
        let combos = try Keys.parse("cmd+a delete Enter esc")
        #expect(combos.map(\.code) == [0, 51, 36, 53])
        #expect(combos[0].flags == .maskCommand)
        #expect(combos[1].flags == [])
    }

    @Test func plusKeyIsShiftEquals() throws {
        #expect(try Keys.parse("cmd++") == [Keys.Combo(code: 24, flags: [.maskCommand, .maskShift])])
        #expect(try Keys.parse("cmd+=") == [Keys.Combo(code: 24, flags: .maskCommand)])
    }

    @Test func rejectsUnknownKeysAndBareModifiers() {
        #expect(throws: ToolError.self) { try Keys.parse("cmd+banana") }
        #expect(throws: ToolError.self) { try Keys.parse("cmd+shift") }
        #expect(throws: ToolError.self) { try Keys.parse("a+b") }
        #expect(throws: ToolError.self) { try Keys.parse("  ") }
    }
}

@Suite struct JSONTests {
    @Test func keepsIntegersAndDoublesApart() throws {
        let value = try JSONDecoder().decode(JSON.self, from: Data(#"{"id": 1, "x": 2.5, "ok": true, "s": "hi"}"#.utf8))
        #expect(value["id"] == .int(1))
        #expect(value["x"] == .double(2.5))
        #expect(value["ok"] == .bool(true))
        #expect(value["s"] == .string("hi"))
        let encoded = String(decoding: try value["id"]!.encoded(), as: UTF8.self)
        #expect(encoded == "1")
    }
}

@Suite struct MCPTests {
    let server = MCPServer(toolbox: Toolbox(
        refs: RefStore(file: FileManager.default.temporaryDirectory.appending(path: "observee-tests/refs.json")),
        loadPolicy: { Policy(auditLog: false) }
    ))

    @Test func initializeEchoesTheProtocolVersion() throws {
        let response = try #require(server.response(to: [
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": ["protocolVersion": "2025-03-26", "capabilities": [:], "clientInfo": ["name": "test", "version": "1"]],
        ]))
        #expect(response["id"] == .int(1))
        #expect(response["result"]?["protocolVersion"] == .string("2025-03-26"))
        #expect(response["result"]?["serverInfo"]?["name"] == .string("observee"))
    }

    @Test func notificationsGetNoReply() {
        #expect(server.response(to: ["jsonrpc": "2.0", "method": "notifications/initialized"]) == nil)
    }

    @Test func listsToolsWithSchemas() throws {
        let response = try #require(server.response(to: ["jsonrpc": "2.0", "id": "a", "method": "tools/list"]))
        let tools = try #require(response["result"]?["tools"]?.array)
        let names = tools.compactMap { $0["name"]?.string }
        #expect(names.contains("screenshot"))
        #expect(names.contains("read_ui"))
        #expect(names.contains("click"))
        let click = try #require(tools.first { $0["name"] == .string("click") })
        #expect(click["inputSchema"]?["type"] == .string("object"))
        #expect(click["annotations"]?["readOnlyHint"] == .bool(false))
    }

    @Test func readOnlyModeHidesActions() {
        let names = Toolbox(readOnly: true).tools.map(\.name)
        #expect(names.sorted() == ["find_text", "list_windows", "read_ui", "screenshot", "wait_for"])
    }

    @Test func unknownToolsAreToolErrors() throws {
        let response = try #require(server.response(to: [
            "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": ["name": "fly", "arguments": [:]],
        ]))
        #expect(response["result"]?["isError"] == .bool(true))
    }

    @Test func unknownMethodsAreProtocolErrors() throws {
        let response = try #require(server.response(to: ["jsonrpc": "2.0", "id": 3, "method": "resources/list"]))
        #expect(response["error"]?["code"] == .int(-32601))
    }
}

@Suite struct CLITests {
    @Test func parsesKeyValueArguments() throws {
        let arguments = try CLI.parse(["x=10", "y=2.5", "text=hello world", "submit=true", "region=[1,2,3,4]"])
        #expect(arguments["x"] == .int(10))
        #expect(arguments["y"] == .double(2.5))
        #expect(arguments["text"] == .string("hello world"))
        #expect(arguments["submit"] == .bool(true))
        #expect(arguments["region"] == [1, 2, 3, 4])
    }

    @Test func parsesAJSONObject() throws {
        #expect(try CLI.parse([#"{"ref": "e3"}"#])["ref"] == .string("e3"))
    }

    @Test func numbersStillWorkAsText() {
        #expect(Arguments(values: ["text": 42]).string("text") == "42")
    }
}

@Suite struct RefTests {
    @Test func normalizesRefs() {
        #expect(RefStore.normalize("e12") == "e12")
        #expect(RefStore.normalize("12") == "e12")
        #expect(RefStore.normalize("[E7]") == "e7")
    }

    @Test func unknownRefsExplainWhatToDo() {
        let store = RefStore(file: FileManager.default.temporaryDirectory.appending(path: "observee-tests/empty-\(UUID()).json"))
        #expect(throws: ToolError.self) { try store.resolve("e1") }
    }
}

@Suite struct MatchingTests {
    @Test func prefersExactThenPrefixThenContains() {
        let names = ["Google Chrome", "Chrome Remote", "Safari", "Safari Technology Preview"]
        #expect(Apps.bestMatch("safari", in: names, name: { $0 }) == "Safari")
        #expect(Apps.bestMatch("chrome", in: names, name: { $0 }) == "Chrome Remote")
        #expect(Apps.bestMatch("technology", in: names, name: { $0 }) == "Safari Technology Preview")
        #expect(Apps.bestMatch("xcode", in: names, name: { $0 }) == nil)
    }
}
