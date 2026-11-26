import AppKit
import CoreGraphics
import Foundation
import Testing
@testable import ObserveeKit

/// Draws black text on white, like a window, so OCR can be tested without screen access.
private func renderText(_ lines: [(String, CGPoint)], size: CGSize) -> CGImage {
    let context = Capture.context(width: Int(size.width), height: Int(size.height))!
    context.setFillColor(CGColor(gray: 1, alpha: 1))
    context.fill(CGRect(origin: .zero, size: size))
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    for (text, topLeft) in lines {
        let attributes: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 28), .foregroundColor: NSColor.black]
        let string = NSAttributedString(string: text, attributes: attributes)
        // AppKit draws from the bottom-left; the test describes positions from the top-left.
        string.draw(at: CGPoint(x: topLeft.x, y: size.height - topLeft.y - string.size().height))
    }
    NSGraphicsContext.restoreGraphicsState()
    return context.makeImage()!
}

@Suite struct OCRTests {
    let image = renderText([("Welcome to observee", CGPoint(x: 40, y: 40)), ("Sign in", CGPoint(x: 400, y: 200))], size: CGSize(width: 800, height: 300))

    @Test func readsEveryLineInReadingOrder() throws {
        let capture = Capture(image: image, area: CGRect(x: 0, y: 0, width: 800, height: 300))
        let lines = try OCR.recognize(capture).map(\.line)
        #expect(lines == ["Welcome to observee", "Sign in"])
    }

    @Test func findsTextAndMapsItToScreenPoints() throws {
        // The image is a 2x capture of a 400×150-point area at (1000, 500).
        let capture = Capture(image: image, area: CGRect(x: 1000, y: 500, width: 400, height: 150))
        let matches = try OCR.recognize(capture, matching: "sign IN")
        let match = try #require(matches.first)
        #expect(matches.count == 1)
        #expect(match.line == "Sign in")
        // "Sign in" was drawn from (400, 200) px, so its center is a bit right of (200, 100) points in.
        #expect((1200...1260).contains(match.center.x))
        #expect((600...625).contains(match.center.y))
    }

    @Test func boxesTheMatchingWordsNotTheWholeLine() throws {
        let capture = Capture(image: image, area: CGRect(x: 0, y: 0, width: 800, height: 300))
        let line = try #require(try OCR.recognize(capture, matching: "Welcome to observee").first)
        let word = try #require(try OCR.recognize(capture, matching: "observee").first)
        #expect(word.frame.width < line.frame.width / 2)
        #expect(word.center.x > line.center.x)
    }
}

@Suite struct CaptureTests {
    @Test func redactsBlockedAreasInImagePixels() throws {
        let white = renderText([], size: CGSize(width: 200, height: 100))
        // A 2x image of a 100×50-point area at (10, 20); black out the right half.
        let capture = Capture(image: white, area: CGRect(x: 10, y: 20, width: 100, height: 50))
            .redacting([CGRect(x: 60, y: 0, width: 500, height: 500)])
        #expect(pixel(capture.image, x: 50, y: 50) == 255)
        #expect(pixel(capture.image, x: 150, y: 50) == 0)
    }

    @Test func scalesToAnExactSize() throws {
        let image = renderText([], size: CGSize(width: 3024, height: 1964))
        let shot = try Capture(image: image, area: CGRect(x: 0, y: 0, width: 1512, height: 982)).shot(size: (1512, 982))
        #expect(shot.width == 1512)
        #expect(shot.height == 982)
        #expect(shot.data.starts(with: [0xFF, 0xD8]))
    }

    @Test func limitsTheLongestEdge() throws {
        let image = renderText([], size: CGSize(width: 4000, height: 1000))
        let shot = try Capture(image: image, area: CGRect(x: 0, y: 0, width: 2000, height: 500)).shot(longestEdge: 1568)
        #expect(shot.width == 1568)
        #expect(shot.height == 392)
    }

    private func pixel(_ image: CGImage, x: Int, y: Int) -> UInt8 {
        let context = Capture.context(width: image.width, height: image.height)!
        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        let data = context.data!.assumingMemoryBound(to: UInt8.self)
        // Rows in memory start at the top.
        return data[y * context.bytesPerRow + x * 4]
    }
}

@Suite struct PolicyTests {
    @Test func blocksByNameOrBundleIDIgnoringCase() {
        let policy = Policy(blockedApps: ["1password", "com.apple.keychainaccess"])
        #expect(policy.isBlocked(names: ["1Password"], bundleID: "com.1password.1password"))
        #expect(policy.isBlocked(names: ["Keychain Access"], bundleID: "com.apple.keychainaccess"))
        #expect(!policy.isBlocked(names: ["Safari"], bundleID: "com.apple.Safari"))
        #expect(!policy.isBlocked(names: ["1Password Helper Thing"], bundleID: nil))
    }

    @Test func parsesConfigWithComments() throws {
        let policy = try Policy.parse(Data("""
            // comment
            { "blockedApps": ["Slack"], /* inline */ "auditLog": false, }
            """.utf8))
        #expect(policy.blockedApps == ["Slack"])
        #expect(policy.auditLog == false)
    }

    @Test func missingSettingsUseDefaults() throws {
        let policy = try Policy.parse(Data("{}".utf8))
        #expect(policy.blockedApps == Policy.defaultBlockedApps)
        #expect(policy.auditLog)
    }

    @Test func aBrokenConfigStillBlocksTheDefaults() throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "observee-tests/bad-\(UUID()).json")
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("{ blockedApps: [".utf8).write(to: file)
        #expect(Policy.load(from: file).blockedApps == Policy.defaultBlockedApps)
    }

    @Test func theWrittenDefaultConfigParses() throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "observee-tests/config-\(UUID()).json")
        try Policy.writeDefaultConfig(to: file)
        let policy = Policy.load(from: file)
        #expect(policy.blockedApps == Policy.defaultBlockedApps)
        #expect(policy.auditLog)
    }
}

@Suite struct AuditLogTests {
    @Test func logsActionsWithoutTypedText() throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "observee-tests/actions-\(UUID()).jsonl")
        AuditLog.record(tool: "type_text", arguments: ["text": "hunter2", "submit": true], result: .text("Typed 7 characters."), to: file)
        AuditLog.record(tool: "click", arguments: ["x": 1, "y": 2], result: ToolResult(content: [.text("nope")], isError: true), to: file)
        let lines = try String(contentsOf: file, encoding: .utf8).split(separator: "\n")
        #expect(lines.count == 2)
        #expect(!lines[0].contains("hunter2"))
        #expect(lines[0].contains("<7 characters>"))
        let second = try JSONDecoder().decode(JSON.self, from: Data(lines[1].utf8))
        #expect(second["tool"] == .string("click"))
        #expect(second["ok"] == .bool(false))
    }
}

@Suite struct TextQueryTests {
    @Test func ignoresCaseAccentsAndSpacing() {
        #expect(TextQuery.isExact("sign in", "Sign  In"))
        #expect(TextQuery.contains("cafe", "Café du Monde"))
        #expect(!TextQuery.isExact("Sign", "Sign in"))
        #expect(TextQuery.ranges(of: "ab", in: "ab xx AB").count == 2)
    }

    @Test func ranksWholeMatchesThenPressableThenOrder() {
        func candidate(_ summary: String, exact: Bool, role: String?) -> Candidate {
            Candidate(summary: summary, center: .zero, source: .accessibility, exact: exact, element: nil, role: role)
        }
        let ranked = Locator.rank([
            candidate("text", exact: false, role: "AXStaticText"),
            candidate("link", exact: false, role: "AXLink"),
            candidate("exact text", exact: true, role: "AXStaticText"),
            candidate("exact button", exact: true, role: "AXButton"),
        ])
        #expect(ranked.map(\.summary) == ["exact button", "exact text", "link", "text"])
    }
}
