import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

struct Shot: Sendable {
    let data: Data
    let width: Int
    let height: Int
    var mimeType: String { "image/jpeg" }
}

/// A full-resolution capture and the part of the screen it shows, in global points.
struct Capture {
    let image: CGImage
    let area: CGRect

    /// Screenshots go through `screencapture`, which needs the same permission as ScreenCaptureKit
    /// but no window-server setup in a command-line process.
    static func screen(_ rect: CGRect) throws -> Capture {
        Capture(image: try run(["-R\(argument(rect))"]), area: rect)
    }

    /// One window, without its shadow, so the image covers exactly its bounds.
    static func window(_ window: WindowInfo) throws -> Capture {
        Capture(image: try run(["-l\(window.id)", "-o"]), area: window.bounds)
    }

    /// Converts a rectangle in global points to this image's pixels, top-left origin.
    func pixels(_ rect: CGRect) -> CGRect {
        let sx = Double(image.width) / area.width, sy = Double(image.height) / area.height
        return CGRect(x: (rect.minX - area.minX) * sx, y: (rect.minY - area.minY) * sy, width: rect.width * sx, height: rect.height * sy)
    }

    /// Paints rectangles (in global points) black, e.g. to hide blocked apps.
    func redacting(_ rects: [CGRect]) -> Capture {
        let visible = rects.map { $0.intersection(area) }.filter { !$0.isNull && !$0.isEmpty }
        guard !visible.isEmpty, let context = Self.context(width: image.width, height: image.height) else { return self }
        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        context.setFillColor(CGColor(gray: 0, alpha: 1))
        for rect in visible {
            let pixel = pixels(rect)
            // CGContext's origin is the bottom-left corner.
            context.fill(CGRect(x: pixel.minX, y: Double(image.height) - pixel.maxY, width: pixel.width, height: pixel.height))
        }
        guard let redacted = context.makeImage() else { return self }
        return Capture(image: redacted, area: area)
    }

    /// Scaled so the longest edge is at most `longestEdge`, or exactly `size` when given.
    func shot(longestEdge: Int? = nil, size: (width: Int, height: Int)? = nil) throws -> Shot {
        var target = size ?? (image.width, image.height)
        if size == nil, let longestEdge, max(image.width, image.height) > longestEdge {
            let scale = Double(longestEdge) / Double(max(image.width, image.height))
            target = (Int((Double(image.width) * scale).rounded()), Int((Double(image.height) * scale).rounded()))
        }
        var output = image
        if target != (image.width, image.height), let context = Self.context(width: target.width, height: target.height) {
            context.interpolationQuality = .high
            context.draw(image, in: CGRect(x: 0, y: 0, width: target.width, height: target.height))
            output = context.makeImage() ?? image
        }
        return try Self.jpeg(output)
    }

    static func jpeg(_ image: CGImage, quality: Double = 0.8) throws -> Shot {
        let data = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil) else {
            throw ToolError("Couldn't encode the screenshot.")
        }
        CGImageDestinationAddImage(destination, image, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
        guard CGImageDestinationFinalize(destination) else { throw ToolError("Couldn't encode the screenshot.") }
        return Shot(data: data as Data, width: image.width, height: image.height)
    }

    static func context(width: Int, height: Int) -> CGContext? {
        CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpace(name: CGColorSpace.sRGB)!,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        )
    }

    private static func run(_ arguments: [String]) throws -> CGImage {
        let directory = FileManager.default.temporaryDirectory.appending(path: "observee", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let file = directory.appending(path: "capture-\(UUID().uuidString).png")
        defer { try? FileManager.default.removeItem(at: file) }

        let result = try Shell.run("/usr/sbin/screencapture", ["-x", "-t", "png"] + arguments + [file.path])
        guard result.status == 0,
              let source = CGImageSourceCreateWithURL(file as CFURL, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else {
            let reason = result.output.isEmpty ? "exit status \(result.status)" : result.output
            throw ToolError("The screenshot failed: \(reason)")
        }
        return image
    }

    private static func argument(_ rect: CGRect) -> String {
        let rect = rect.integral
        return "\(Int(rect.minX)),\(Int(rect.minY)),\(Int(rect.width)),\(Int(rect.height))"
    }
}
