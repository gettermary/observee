use crate::util::{Result, fail, number};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// In global screen points, with the origin at the main display's top-left corner and y down.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }

    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }

    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn is_empty(&self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    pub fn contains(&self, point: Point) -> bool {
        point.x >= self.x && point.x < self.max_x() && point.y >= self.y && point.y < self.max_y()
    }

    pub fn intersection(&self, other: &Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let max_x = self.max_x().min(other.max_x());
        let max_y = self.max_y().min(other.max_y());
        (max_x > x && max_y > y).then(|| Rect::new(x, y, max_x - x, max_y - y))
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.intersection(other).is_some()
    }

    /// The smallest rectangle with whole-number edges that contains this one.
    pub fn integral(&self) -> Rect {
        let x = self.x.floor();
        let y = self.y.floor();
        Rect::new(x, y, self.max_x().ceil() - x, self.max_y().ceil() - y)
    }
}

pub const DEFAULT_MAX_EDGE: f64 = 1568.0;

/// The longest screenshot edge in pixels. Claude sees larger images downscaled, which would break
/// the mapping between what it sees and where it clicks. `OBSERVEE_MAX_EDGE` overrides it.
pub fn max_edge() -> f64 {
    std::env::var("OBSERVEE_MAX_EDGE")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(DEFAULT_MAX_EDGE)
        .max(256.0)
}

/// One display, and the mapping between its screen points and the pixels of its screenshot.
/// Every x, y the agent sees or sends is in screenshot pixels, so this is the only conversion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    /// 1 is the main display.
    pub number: usize,
    pub bounds: Rect,
    pub max_edge: f64,
}

impl Display {
    pub fn is_main(&self) -> bool {
        self.number == 1
    }

    pub fn scale(&self) -> f64 {
        (self.max_edge / self.bounds.width.max(self.bounds.height)).min(1.0)
    }

    pub fn image_width(&self) -> u32 {
        (self.bounds.width * self.scale()).round() as u32
    }

    pub fn image_height(&self) -> u32 {
        (self.bounds.height * self.scale()).round() as u32
    }

    pub fn to_image(self, point: Point) -> Point {
        let scale = self.scale();
        Point::new(((point.x - self.bounds.x) * scale).round(), ((point.y - self.bounds.y) * scale).round())
    }

    pub fn to_image_rect(self, rect: Rect) -> Rect {
        let origin = self.to_image(Point::new(rect.x, rect.y));
        let scale = self.scale();
        Rect::new(origin.x, origin.y, (rect.width * scale).round(), (rect.height * scale).round())
    }

    pub fn to_screen(self, x: f64, y: f64) -> Point {
        let scale = self.scale();
        Point::new(self.bounds.x + x / scale, self.bounds.y + y / scale)
    }

    pub fn to_screen_rect(self, rect: Rect) -> Rect {
        let origin = self.to_screen(rect.x, rect.y);
        let scale = self.scale();
        Rect::new(origin.x, origin.y, rect.width / scale, rect.height / scale)
    }
}

/// The displays at one moment, read once per tool call.
#[derive(Clone, Debug)]
pub struct Screen {
    pub displays: Vec<Display>,
}

impl Screen {
    /// `bounds` must list the main display first.
    pub fn new(bounds: Vec<Rect>, max_edge: f64) -> Self {
        let displays = bounds
            .into_iter()
            .enumerate()
            .map(|(index, bounds)| Display { number: index + 1, bounds, max_edge })
            .collect();
        Self { displays }
    }

    pub fn display(&self, number: Option<usize>) -> Result<&Display> {
        let number = number.unwrap_or(1);
        match self.displays.iter().find(|display| display.number == number) {
            Some(display) => Ok(display),
            None => fail(format!(
                "There's no display {number}. This computer has {} (see list_windows).",
                self.displays.len()
            )),
        }
    }

    /// The display a point is on, or the nearest one for points just off screen.
    pub fn display_containing(&self, point: Point) -> Option<&Display> {
        self.displays.iter().find(|display| display.bounds.contains(point)).or_else(|| {
            self.displays.iter().min_by(|a, b| distance(point, &a.bounds).total_cmp(&distance(point, &b.bounds)))
        })
    }

    /// Converts an agent's x, y on a display's screenshot to a global screen point.
    pub fn point(&self, x: f64, y: f64, display: Option<usize>) -> Result<Point> {
        let display = self.display(display)?;
        let (width, height) = (f64::from(display.image_width()), f64::from(display.image_height()));
        if !(0.0..=width).contains(&x) || !(0.0..=height).contains(&y) {
            return fail(format!(
                "({}, {}) is outside display {}, whose screenshot is {}×{}.",
                number(x),
                number(y),
                display.number,
                display.image_width(),
                display.image_height()
            ));
        }
        Ok(display.to_screen(x, y))
    }

    /// "(x, y)" in screenshot pixels, plus the display number when it isn't the main one.
    pub fn label(&self, point: Point) -> String {
        match self.display_containing(point) {
            Some(display) => {
                let image = display.to_image(point);
                format!("({}, {}{})", number(image.x), number(image.y), suffix(display))
            }
            None => format!("({}, {})", number(point.x), number(point.y)),
        }
    }

    pub fn label_rect(&self, rect: Rect) -> String {
        match self.display_containing(rect.center()) {
            Some(display) => {
                let image = display.to_image_rect(rect);
                format!(
                    "({}, {}, {}, {}{})",
                    number(image.x),
                    number(image.y),
                    number(image.width),
                    number(image.height),
                    suffix(display)
                )
            }
            None => {
                format!("({}, {}, {}, {})", number(rect.x), number(rect.y), number(rect.width), number(rect.height))
            }
        }
    }
}

fn suffix(display: &Display) -> String {
    if display.is_main() { String::new() } else { format!(", display {}", display.number) }
}

fn distance(point: Point, rect: &Rect) -> f64 {
    let dx = (rect.x - point.x).max(0.0).max(point.x - rect.max_x());
    let dy = (rect.y - point.y).max(0.0).max(point.y - rect.max_y());
    dx * dx + dy * dy
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laptop_and_monitor() -> Screen {
        Screen::new(vec![Rect::new(0.0, 0.0, 1512.0, 982.0), Rect::new(1512.0, -200.0, 1920.0, 1080.0)], 1568.0)
    }

    #[test]
    fn small_displays_are_one_pixel_per_point() {
        let screen = laptop_and_monitor();
        let laptop = screen.display(None).unwrap();
        assert_eq!(laptop.scale(), 1.0);
        assert_eq!((laptop.image_width(), laptop.image_height()), (1512, 982));
    }

    #[test]
    fn large_displays_are_scaled_to_the_max_edge() {
        let screen = laptop_and_monitor();
        let monitor = screen.display(Some(2)).unwrap();
        assert_eq!((monitor.image_width(), monitor.image_height()), (1568, 882));
    }

    #[test]
    fn points_round_trip_through_screenshot_pixels() {
        let screen = laptop_and_monitor();
        let monitor = screen.display(Some(2)).unwrap();
        let point = monitor.to_screen(784.0, 441.0);
        assert!((point.x - (1512.0 + 960.0)).abs() < 0.001);
        assert!((point.y - (-200.0 + 540.0)).abs() < 0.001);
        assert_eq!(monitor.to_image(point), Point::new(784.0, 441.0));
    }

    #[test]
    fn labels_name_the_display_only_when_it_is_not_main() {
        let screen = laptop_and_monitor();
        assert_eq!(screen.label(Point::new(100.0, 50.0)), "(100, 50)");
        assert_eq!(screen.label(Point::new(2472.0, 340.0)), "(784, 441, display 2)");
    }

    #[test]
    fn points_outside_the_screenshot_are_rejected() {
        let screen = laptop_and_monitor();
        assert!(screen.point(1600.0, 10.0, Some(1)).is_err());
        assert!(screen.point(10.0, 10.0, Some(3)).is_err());
        assert!((screen.point(1568.0, 0.0, Some(2)).unwrap().x - 3432.0).abs() < 0.001);
    }

    #[test]
    fn intersections() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(a.intersection(&Rect::new(5.0, 5.0, 10.0, 10.0)), Some(Rect::new(5.0, 5.0, 5.0, 5.0)));
        assert_eq!(a.intersection(&Rect::new(10.0, 0.0, 5.0, 5.0)), None);
    }
}
