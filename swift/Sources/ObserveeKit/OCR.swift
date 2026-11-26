import CoreGraphics
import Foundation
import Vision

/// A piece of text read from pixels, positioned in global screen points.
struct RecognizedText: Sendable {
    /// The whole line the text was found in.
    let line: String
    let frame: CGRect
    let confidence: Float

    var center: CGPoint { CGPoint(x: frame.midX, y: frame.midY) }
}

/// On-device text recognition with Vision (the engine behind Live Text). It reads apps that
/// Accessibility can't, such as games, canvases and remote desktops.
enum OCR {
    /// Every line of text, or, with a query, every place the query appears (one result per match,
    /// framed tightly around the matching words).
    static func recognize(_ capture: Capture, matching query: String? = nil) throws -> [RecognizedText] {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = true
        request.automaticallyDetectsLanguage = true
        try VNImageRequestHandler(cgImage: capture.image).perform([request])

        var found: [RecognizedText] = []
        for observation in request.results ?? [] {
            guard let candidate = observation.topCandidates(1).first else { continue }
            let line = candidate.string
            guard let query, !query.isEmpty else {
                found.append(RecognizedText(line: line, frame: frame(observation.boundingBox, in: capture.area), confidence: candidate.confidence))
                continue
            }
            for range in TextQuery.ranges(of: query, in: line) {
                let box = (try? candidate.boundingBox(for: range))?.boundingBox ?? observation.boundingBox
                found.append(RecognizedText(line: line, frame: frame(box, in: capture.area), confidence: candidate.confidence))
            }
        }
        // Reading order: top to bottom, then left to right within a row.
        return found.sorted { a, b in
            abs(a.frame.midY - b.frame.midY) > min(a.frame.height, b.frame.height) / 2
                ? a.frame.midY < b.frame.midY
                : a.frame.minX < b.frame.minX
        }
    }

    /// Vision boxes are normalized with the origin at the bottom-left.
    private static func frame(_ box: CGRect, in area: CGRect) -> CGRect {
        CGRect(
            x: area.minX + box.minX * area.width,
            y: area.minY + (1 - box.maxY) * area.height,
            width: box.width * area.width,
            height: box.height * area.height
        )
    }
}

/// How observee compares text a model asked for with text on screen: ignoring case, accents,
/// full-width forms and extra spaces.
enum TextQuery {
    static let options: String.CompareOptions = [.caseInsensitive, .diacriticInsensitive, .widthInsensitive]

    static func normalize(_ text: String) -> String {
        text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
    }

    static func isExact(_ query: String, _ text: String) -> Bool {
        normalize(text).compare(normalize(query), options: options) == .orderedSame
    }

    static func contains(_ query: String, _ text: String) -> Bool {
        normalize(text).range(of: normalize(query), options: options) != nil
    }

    static func ranges(of query: String, in text: String) -> [Range<String.Index>] {
        let query = normalize(query)
        guard !query.isEmpty else { return [] }
        var ranges: [Range<String.Index>] = []
        var start = text.startIndex
        while start < text.endIndex, let range = text.range(of: query, options: options, range: start..<text.endIndex) {
            ranges.append(range)
            start = range.upperBound
        }
        return ranges
    }
}
