//! On-device text recognition with Vision, the engine behind Live Text.

use std::ops::Range;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, msg_send};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSRange, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRecognizedText, VNRectangleObservation, VNRequest,
    VNRequestTextRecognitionLevel,
};

use crate::frame::Frame;
use crate::geometry::Rect;
use crate::platform::OcrText;
use crate::text;
use crate::util::{Result, ToolError};

/// A Vision box: normalized, with the origin at the bottom-left.
type Normalized = objc2_core_foundation::CGRect;

pub fn recognize(frame: &Frame, query: Option<&str>) -> Result<Vec<OcrText>> {
    let png = frame.png()?;
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setUsesLanguageCorrection(true);
    request.setAutomaticallyDetectsLanguage(true);

    let data = NSData::with_bytes(&png);
    let options: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
    let handler = VNImageRequestHandler::initWithData_options(VNImageRequestHandler::alloc(), &data, &options);
    let base: &VNRequest = &request;
    handler
        .performRequests_error(&NSArray::from_slice(&[base]))
        .map_err(|error| ToolError(format!("Text recognition failed: {}", error.localizedDescription())))?;

    let mut found = Vec::new();
    for observation in request.results().iter().flat_map(|results| results.iter()) {
        let Some(candidate) = observation.topCandidates(1).firstObject() else { continue };
        let line = candidate.string().to_string();
        let line_box = unsafe { observation.boundingBox() };
        match query {
            None => found.push(OcrText { frame: to_points(frame, line_box), line }),
            Some(query) => {
                for range in text::ranges(query, &line) {
                    let tight = word_box(&candidate, &line, range.clone())
                        .unwrap_or_else(|| proportional(line_box, &line, range));
                    found.push(OcrText { line: line.clone(), frame: to_points(frame, tight) });
                }
            }
        }
    }
    // Reading order: top to bottom, then left to right within a row.
    found.sort_by(|a, b| {
        let same_row = (a.frame.center().y - b.frame.center().y).abs() <= a.frame.height.min(b.frame.height) / 2.0;
        if same_row { a.frame.x.total_cmp(&b.frame.x) } else { a.frame.y.total_cmp(&b.frame.y) }
    });
    Ok(found)
}

/// Vision's own box for the matching characters.
fn word_box(candidate: &VNRecognizedText, line: &str, range: Range<usize>) -> Option<Normalized> {
    let start: usize = line.chars().take(range.start).map(char::len_utf16).sum();
    let length: usize = line.chars().skip(range.start).take(range.len()).map(char::len_utf16).sum();
    let observation: std::result::Result<Retained<VNRectangleObservation>, Retained<NSError>> =
        unsafe { msg_send![candidate, boundingBoxForRange: NSRange::new(start, length), error: _] };
    observation.ok().map(|observation| unsafe { observation.boundingBox() })
}

/// A share of the line's box by character count, if Vision can't box the range.
fn proportional(line_box: Normalized, line: &str, range: Range<usize>) -> Normalized {
    let count = line.chars().count().max(1) as f64;
    let mut tight = line_box;
    tight.origin.x += line_box.size.width * range.start as f64 / count;
    tight.size.width = line_box.size.width * range.len() as f64 / count;
    tight
}

fn to_points(frame: &Frame, normalized: Normalized) -> Rect {
    let area = frame.area;
    Rect::new(
        area.x + normalized.origin.x * area.width,
        area.y + (1.0 - normalized.origin.y - normalized.size.height) * area.height,
        normalized.size.width * area.width,
        normalized.size.height * area.height,
    )
}
