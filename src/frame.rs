use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use crate::geometry::Rect;
use crate::util::{Result, ToolError};

/// A full-resolution capture and the part of the screen it shows, in global points.
pub struct Frame {
    pub image: RgbaImage,
    pub area: Rect,
    /// The PNG it was decoded from, kept so OCR doesn't have to encode it again.
    png: Option<Vec<u8>>,
}

/// A screenshot ready to send: JPEG bytes and size.
#[derive(Clone, Debug)]
pub struct Shot {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl Shot {
    pub fn mime_type(&self) -> &'static str {
        "image/jpeg"
    }
}

impl Frame {
    #[cfg_attr(not(test), allow(dead_code))] // For backends that capture raw pixels.
    pub fn new(image: RgbaImage, area: Rect) -> Self {
        Self { image, area, png: None }
    }

    pub fn from_png(bytes: Vec<u8>, area: Rect) -> Result<Self> {
        let image = image::load_from_memory_with_format(&bytes, ImageFormat::Png)
            .map_err(|error| ToolError(format!("The screenshot couldn't be read: {error}")))?
            .to_rgba8();
        Ok(Self { image, area, png: Some(bytes) })
    }

    /// Converts a rectangle in global points to this image's pixels.
    pub fn pixels(&self, rect: Rect) -> Rect {
        let sx = f64::from(self.image.width()) / self.area.width;
        let sy = f64::from(self.image.height()) / self.area.height;
        Rect::new((rect.x - self.area.x) * sx, (rect.y - self.area.y) * sy, rect.width * sx, rect.height * sy)
    }

    /// Paints rectangles (in global points) black, e.g. to hide blocked apps.
    pub fn redacting(mut self, rects: &[Rect]) -> Self {
        let (width, height) = (self.image.width(), self.image.height());
        for rect in rects {
            let Some(visible) = rect.intersection(&self.area) else { continue };
            let pixels = self.pixels(visible).integral();
            let x0 = pixels.x.max(0.0) as u32;
            let y0 = pixels.y.max(0.0) as u32;
            let x1 = (pixels.max_x().max(0.0) as u32).min(width);
            let y1 = (pixels.max_y().max(0.0) as u32).min(height);
            for y in y0..y1 {
                for x in x0..x1 {
                    self.image.put_pixel(x, y, Rgba([0, 0, 0, 255]));
                }
            }
            self.png = None;
        }
        self
    }

    /// The image as PNG, for OCR engines that take encoded images.
    pub fn png(&self) -> Result<Vec<u8>> {
        if let Some(png) = &self.png {
            return Ok(png.clone());
        }
        let mut bytes = Vec::new();
        self.image
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .map_err(|error| ToolError(format!("Couldn't encode the image: {error}")))?;
        Ok(bytes)
    }

    /// A JPEG scaled to exactly `size`, or so its longest edge is at most `longest_edge`.
    pub fn shot(&self, longest_edge: Option<u32>, size: Option<(u32, u32)>) -> Result<Shot> {
        let (width, height) = (self.image.width(), self.image.height());
        let target = size.unwrap_or_else(|| match longest_edge {
            Some(edge) if width.max(height) > edge => {
                let scale = f64::from(edge) / f64::from(width.max(height));
                (
                    (f64::from(width) * scale).round().max(1.0) as u32,
                    (f64::from(height) * scale).round().max(1.0) as u32,
                )
            }
            _ => (width, height),
        });
        let scaled;
        let image = if target == (width, height) {
            &self.image
        } else {
            scaled = image::imageops::resize(&self.image, target.0, target.1, FilterType::Triangle);
            &scaled
        };
        jpeg(image)
    }
}

pub fn jpeg(image: &RgbaImage) -> Result<Shot> {
    let rgb = DynamicImage::ImageRgba8(image.clone()).to_rgb8();
    let mut data = Vec::new();
    JpegEncoder::new_with_quality(&mut data, 80)
        .encode_image(&rgb)
        .map_err(|error| ToolError(format!("Couldn't encode the screenshot: {error}")))?;
    Ok(Shot { data, width: image.width(), height: image.height() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]))
    }

    #[test]
    fn redacts_blocked_areas_in_image_pixels() {
        // A 2x image of a 100×50-point area at (10, 20); black out everything right of x = 60.
        let frame = Frame::new(white(200, 100), Rect::new(10.0, 20.0, 100.0, 50.0))
            .redacting(&[Rect::new(60.0, 0.0, 500.0, 500.0)]);
        assert_eq!(frame.image.get_pixel(50, 50)[0], 255);
        assert_eq!(frame.image.get_pixel(150, 50)[0], 0);
    }

    #[test]
    fn scales_to_an_exact_size() {
        let shot =
            Frame::new(white(3024, 1964), Rect::new(0.0, 0.0, 1512.0, 982.0)).shot(None, Some((1512, 982))).unwrap();
        assert_eq!((shot.width, shot.height), (1512, 982));
        assert!(shot.data.starts_with(&[0xFF, 0xD8]));
    }

    #[test]
    fn limits_the_longest_edge() {
        let shot = Frame::new(white(4000, 1000), Rect::new(0.0, 0.0, 2000.0, 500.0)).shot(Some(1568), None).unwrap();
        assert_eq!((shot.width, shot.height), (1568, 392));
    }

    #[test]
    fn converts_points_to_pixels() {
        let frame = Frame::new(white(200, 100), Rect::new(10.0, 20.0, 100.0, 50.0));
        assert_eq!(frame.pixels(Rect::new(20.0, 30.0, 10.0, 5.0)), Rect::new(20.0, 20.0, 20.0, 10.0));
    }
}
