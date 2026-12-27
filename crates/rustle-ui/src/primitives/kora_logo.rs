//! Canvas-rendered Kora wordmark with the brand hover pose.

use iced::widget::Canvas;
use iced::widget::canvas::{Frame, Geometry, LineCap, LineJoin, Path, Program, Stroke};
use iced::{Color, Element, Point, Rectangle, Renderer, Size, Theme, mouse};

use crate::animation::KoraLogoPose;

const DEFAULT_WIDTH: f32 = 128.0;
const VIEWBOX_WIDTH: f32 = 544.0;
const VIEWBOX_TOP: f32 = 20.0;
const VIEWBOX_HEIGHT: f32 = 220.0;
const WORDMARK_ASPECT: f32 = VIEWBOX_HEIGHT / VIEWBOX_WIDTH;
// Room for the 600ms hover transform: scale(1.04) around center + 6px lift.
const HOVER_PAD_X: f32 = 4.0;
const HOVER_PAD_Y: f32 = 8.0;

const STROKE_WIDTH: f32 = 28.0;
const STRING_STROKE_WIDTH: f32 = 7.0;
const RING_RADIUS: f32 = 59.0;
const O_PIVOT: (f32, f32) = (212.0, 161.0);
const BAR_X: [f32; 3] = [191.0, 212.0, 233.0];
const BAR_TOP: [f32; 3] = [129.0, 120.0, 129.0];
const BAR_BOTTOM: [f32; 3] = [193.0, 202.0, 193.0];

/// Kora wordmark canvas program.
#[derive(Debug, Clone, Copy)]
pub struct KoraLogo {
    width: f32,
    pose: KoraLogoPose,
}

impl KoraLogo {
    pub fn new(pose: KoraLogoPose) -> Self {
        Self {
            width: DEFAULT_WIDTH,
            pose,
        }
    }

    /// Sets the wordmark width; the returned element adds hover padding.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(1.0);
        self
    }

    pub fn canvas_size(&self) -> (f32, f32) {
        canvas_size(self.width)
    }

    /// Build a fixed-size canvas element for this wordmark pose.
    pub fn view<'a, Message: 'a>(self) -> Element<'a, Message> {
        let (width, height) = self.canvas_size();
        Canvas::new(self).width(width).height(height).into()
    }
}

fn canvas_size(width: f32) -> (f32, f32) {
    (
        width + HOVER_PAD_X * 2.0,
        width * WORDMARK_ASPECT + HOVER_PAD_Y * 2.0,
    )
}

struct Projection {
    unit: f32,
    origin: Point,
    center: Point,
    outer: f32,
    offset_y: f32,
    beat: f32,
}

impl Projection {
    fn new(size: Size, pose: KoraLogoPose) -> Self {
        let inner_width = (size.width - HOVER_PAD_X * 2.0).max(1.0);
        let unit = inner_width / VIEWBOX_WIDTH;
        let inner_height = VIEWBOX_HEIGHT * unit;
        let origin = Point::new(HOVER_PAD_X, (size.height - inner_height).max(0.0) / 2.0);
        Self {
            unit,
            origin,
            center: Point::new(origin.x + inner_width / 2.0, origin.y + inner_height / 2.0),
            outer: pose.scale,
            offset_y: pose.offset_y,
            beat: pose.beat_scale,
        }
    }

    /// Project SVG wordmark coordinates through the outer hover transform.
    fn raw(&self, x: f32, y: f32) -> Point {
        let base = Point::new(
            self.origin.x + x * self.unit,
            self.origin.y + (y - VIEWBOX_TOP) * self.unit,
        );
        Point::new(
            self.center.x + (base.x - self.center.x) * self.outer,
            self.center.y + (base.y - self.center.y) * self.outer + self.offset_y,
        )
    }

    /// Apply the "o" group's scale around `(212, 161)`, then the outer pose.
    fn o(&self, x: f32, y: f32) -> Point {
        let ox = O_PIVOT.0 + (x - O_PIVOT.0) * self.beat;
        let oy = O_PIVOT.1 + (y - O_PIVOT.1) * self.beat;
        self.raw(ox, oy)
    }
}

impl<Message> Program<Message> for KoraLogo {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        draw_wordmark(&mut frame, bounds.size(), self.pose, theme);
        vec![frame.into_geometry()]
    }
}

fn draw_wordmark(frame: &mut Frame, size: Size, pose: KoraLogoPose, theme: &Theme) {
    let projection = Projection::new(size, pose);
    let (ink, coral) = brand_colors(theme);
    let ink_width = STROKE_WIDTH * projection.unit * projection.outer;
    let coral_width = ink_width * projection.beat;
    let string_width = STRING_STROKE_WIDTH * projection.unit * projection.outer * projection.beat;

    let k = Path::new(|builder| {
        builder.move_to(projection.raw(20.0, 44.0));
        builder.line_to(projection.raw(20.0, 220.0));
        builder.move_to(projection.raw(104.0, 102.0));
        builder.line_to(projection.raw(34.0, 163.0));
        builder.line_to(projection.raw(108.0, 220.0));
    });
    frame.stroke(&k, round_stroke(ink, ink_width));

    let r = Path::new(|builder| {
        builder.move_to(projection.raw(315.0, 102.0));
        builder.line_to(projection.raw(315.0, 220.0));
        builder.move_to(projection.raw(315.0, 152.0));
        builder.bezier_curve_to(
            projection.raw(315.0, 120.0),
            projection.raw(340.0, 102.0),
            projection.raw(374.0, 102.0),
        );
    });
    frame.stroke(&r, round_stroke(ink, ink_width));

    let a_ring = Path::circle(
        projection.raw(462.0, 161.0),
        RING_RADIUS * projection.unit * projection.outer,
    );
    frame.stroke(&a_ring, round_stroke(ink, ink_width));

    let a_stem = Path::line(projection.raw(522.0, 102.0), projection.raw(522.0, 220.0));
    frame.stroke(&a_stem, round_stroke(ink, ink_width));

    let o_ring = Path::circle(
        projection.raw(O_PIVOT.0, O_PIVOT.1),
        RING_RADIUS * projection.unit * projection.outer * projection.beat,
    );
    frame.stroke(&o_ring, round_stroke(coral, coral_width));

    for index in 0..BAR_X.len() {
        let dx = pose.string_offsets[index];
        let bar = Path::line(
            projection.o(BAR_X[index] + dx, BAR_TOP[index]),
            projection.o(BAR_X[index] + dx, BAR_BOTTOM[index]),
        );
        frame.stroke(&bar, round_stroke(coral, string_width));
    }
}

fn round_stroke(color: Color, width: f32) -> Stroke<'static> {
    Stroke::default()
        .with_color(color)
        .with_width(width)
        .with_line_cap(LineCap::Round)
        .with_line_join(LineJoin::Round)
}

fn brand_colors(theme: &Theme) -> (Color, Color) {
    let ink = if crate::theme::is_dark_theme(theme) {
        Color::from_rgb8(0xFF, 0xF7, 0xF2)
    } else {
        Color::from_rgb8(0x1A, 0x0F, 0x2E)
    };
    (ink, Color::from_rgb8(0xFF, 0x6B, 0x5E))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_inside(point: Point, width: f32, height: f32) {
        assert!(
            point.x >= 0.0 && point.x <= width && point.y >= 0.0 && point.y <= height,
            "{point:?} escaped {width}x{height}"
        );
    }

    #[test]
    fn canvas_size_keeps_wordmark_aspect_and_adds_hover_padding() {
        let logo = KoraLogo::new(KoraLogoPose::REST).width(128.0);
        let (width, height) = logo.canvas_size();
        assert_eq!(width, 136.0);
        assert!((height - (128.0 * 220.0 / 544.0 + 16.0)).abs() < 0.001);
    }

    #[test]
    fn extreme_hover_pose_stays_inside_canvas() {
        let logo = KoraLogo::new(KoraLogoPose {
            offset_y: -6.0,
            scale: 1.04,
            beat_scale: 1.08,
            string_offsets: [4.0, -4.0, 4.0],
        })
        .width(128.0);
        let (width, height) = logo.canvas_size();
        let projection = Projection::new(Size::new(width, height), logo.pose);

        // Wordmark ink extents include the 14-unit stroke radius.
        for (x, y) in [(20.0, 30.0), (20.0, 234.0), (6.0, 161.0), (536.0, 161.0)] {
            assert_inside(projection.raw(x, y), width, height);
        }

        // Coral "o" extents include the beat scale and its stroke radius.
        for (x, y) in [
            (O_PIVOT.0, O_PIVOT.1 - RING_RADIUS - STROKE_WIDTH / 2.0),
            (O_PIVOT.0 + RING_RADIUS + STROKE_WIDTH / 2.0, O_PIVOT.1),
        ] {
            assert_inside(projection.o(x, y), width, height);
        }
    }
}
