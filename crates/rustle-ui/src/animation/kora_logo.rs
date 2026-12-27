//! Hover motion state for the Kora wordmark.
//!
//! Mirrors the SVG/CSS contract from the brand source: a 600ms lift-and-scale
//! transition plus, while hovered, a 1.4s "o" beat and a staggered 0.7s pluck
//! on the three "o" strings.

use std::time::{Duration, Instant};

use super::hover::{ScalarTransition, TransitionCurve, cubic_bezier};

const HOVER_DURATION: Duration = Duration::from_millis(600);
const HOVER_LIFT: f32 = -6.0;
const HOVER_SCALE: f32 = 1.04;

const BEAT_PERIOD: f32 = 1.4;
const BEAT_SCALE: f32 = 1.08;

const PLUCK_PERIOD: f32 = 0.7;
const PLUCK_DISTANCE: f32 = 4.0;
const PLUCK_DELAYS: [f32; 3] = [0.0, 0.12, 0.24];

/// Rendered pose of the Kora wordmark for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KoraLogoPose {
    /// Outer vertical offset in logical pixels.
    pub offset_y: f32,
    /// Outer uniform scale around the wordmark center.
    pub scale: f32,
    /// Extra scale for the coral "o" ring and its strings around `(212, 161)`.
    pub beat_scale: f32,
    /// Horizontal offsets in SVG user units for the three strings.
    pub string_offsets: [f32; 3],
}

impl KoraLogoPose {
    pub const REST: Self = Self {
        offset_y: 0.0,
        scale: 1.0,
        beat_scale: 1.0,
        string_offsets: [0.0; 3],
    };
}

impl Default for KoraLogoPose {
    fn default() -> Self {
        Self::REST
    }
}

/// Hover and looping animation state for the Kora wordmark.
#[derive(Debug, Clone)]
pub struct KoraLogoAnimation {
    hovered: bool,
    transition: ScalarTransition,
    hover_started: Option<Instant>,
    elapsed: Duration,
}

impl Default for KoraLogoAnimation {
    fn default() -> Self {
        Self::new()
    }
}

impl KoraLogoAnimation {
    pub fn new() -> Self {
        Self {
            hovered: false,
            transition: ScalarTransition::new(0.0, HOVER_DURATION, TransitionCurve::Logo),
            hover_started: None,
            elapsed: Duration::ZERO,
        }
    }

    /// Start or stop the hover pose and looping accent animations.
    pub fn set_hovered(&mut self, hovered: bool) {
        self.set_hovered_at(hovered, Instant::now());
    }

    fn set_hovered_at(&mut self, hovered: bool, now: Instant) {
        if self.hovered == hovered {
            return;
        }

        self.hovered = hovered;
        self.transition
            .set_target_at(if hovered { 1.0 } else { 0.0 }, now);
        self.hover_started = hovered.then_some(now);
        self.elapsed = Duration::ZERO;
    }

    /// Whether either the outer transition or the hover loop needs frames.
    pub fn is_animating(&self) -> bool {
        self.hovered || self.transition.is_animating()
    }

    /// Advance the transition and hover loop clock to `now`.
    pub fn tick(&mut self, now: Instant) {
        self.transition.tick(now);
        if self.hovered
            && let Some(started) = self.hover_started
        {
            self.elapsed = now.saturating_duration_since(started);
        }
    }

    /// Sample the current pose.
    pub fn pose(&self) -> KoraLogoPose {
        let progress = self.transition.value();
        let outer = KoraLogoPose {
            offset_y: HOVER_LIFT * progress,
            scale: 1.0 + (HOVER_SCALE - 1.0) * progress,
            ..KoraLogoPose::REST
        };

        if !self.hovered {
            return outer;
        }

        KoraLogoPose {
            beat_scale: beat_scale(self.elapsed),
            string_offsets: std::array::from_fn(|index| {
                pluck_offset(self.elapsed, PLUCK_DELAYS[index])
            }),
            ..outer
        }
    }
}

fn ease_in_out(progress: f32) -> f32 {
    cubic_bezier(progress, 0.42, 0.0, 0.58, 1.0)
}

fn beat_scale(elapsed: Duration) -> f32 {
    let phase = (elapsed.as_secs_f32() % BEAT_PERIOD) / BEAT_PERIOD;
    if phase < 0.5 {
        1.0 + (BEAT_SCALE - 1.0) * ease_in_out(phase / 0.5)
    } else {
        BEAT_SCALE - (BEAT_SCALE - 1.0) * ease_in_out((phase - 0.5) / 0.5)
    }
}

fn pluck_offset(elapsed: Duration, delay_secs: f32) -> f32 {
    let active = elapsed.as_secs_f32() - delay_secs;
    if active < 0.0 {
        return 0.0;
    }

    let phase = (active % PLUCK_PERIOD) / PLUCK_PERIOD;
    if phase < 0.25 {
        PLUCK_DISTANCE * ease_in_out(phase / 0.25)
    } else if phase < 0.75 {
        let eased = ease_in_out((phase - 0.25) / 0.5);
        PLUCK_DISTANCE - 2.0 * PLUCK_DISTANCE * eased
    } else {
        let eased = ease_in_out((phase - 0.75) / 0.25);
        -PLUCK_DISTANCE + PLUCK_DISTANCE * eased
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    #[test]
    fn hover_transition_lifts_and_scales_over_600ms() {
        let start = Instant::now();
        let mut animation = KoraLogoAnimation::new();
        assert_eq!(animation.pose(), KoraLogoPose::REST);

        animation.set_hovered_at(true, start);
        animation.tick(start + ms(300));
        let mid = animation.pose();
        assert!(mid.offset_y < -3.0 && mid.offset_y > HOVER_LIFT);
        assert!(mid.scale > 1.0 && mid.scale < HOVER_SCALE);
        assert!(animation.is_animating());

        animation.tick(start + ms(600));
        let hovered = animation.pose();
        assert_eq!(hovered.offset_y, HOVER_LIFT);
        assert_eq!(hovered.scale, HOVER_SCALE);
        assert!(animation.is_animating(), "hover loop keeps frames alive");

        animation.set_hovered_at(false, start + ms(600));
        animation.tick(start + ms(1200));
        assert_eq!(animation.pose(), KoraLogoPose::REST);
        assert!(!animation.is_animating());
    }

    #[test]
    fn beat_matches_keyframes_and_period() {
        let cases = [
            (0, 1.0),
            (350, 1.04),
            (700, 1.08),
            (1050, 1.04),
            (1400, 1.0),
            (2100, 1.08),
        ];
        for (elapsed_ms, expected) in cases {
            let actual = beat_scale(ms(elapsed_ms));
            assert!(
                (actual - expected).abs() < 0.001,
                "beat at {elapsed_ms}ms: {actual} != {expected}"
            );
        }
    }

    #[test]
    fn pluck_matches_keyframes_and_stagger() {
        let cases = [(0, 0.0), (175, 4.0), (525, -4.0), (700, 0.0), (875, 4.0)];
        for (elapsed_ms, expected) in cases {
            let actual = pluck_offset(ms(elapsed_ms), 0.0);
            assert!(
                (actual - expected).abs() < 0.001,
                "pluck at {elapsed_ms}ms: {actual} != {expected}"
            );
        }

        assert_eq!(pluck_offset(ms(50), 0.12), 0.0);
        assert!((pluck_offset(ms(295), 0.12) - 4.0).abs() < 0.001);
        assert_eq!(pluck_offset(ms(200), 0.24), 0.0);
        assert!((pluck_offset(ms(415), 0.24) - 4.0).abs() < 0.001);
    }

    #[test]
    fn leaving_hover_resets_loop_while_outer_pose_eases_back() {
        let start = Instant::now();
        let mut animation = KoraLogoAnimation::new();
        animation.set_hovered_at(true, start);
        animation.tick(start + ms(700));

        let hovered = animation.pose();
        assert!((hovered.beat_scale - 1.08).abs() < 0.001);
        assert!(!hovered.string_offsets.iter().all(|offset| *offset == 0.0));

        animation.set_hovered_at(false, start + ms(700));
        let released = animation.pose();
        assert_eq!(released.beat_scale, 1.0);
        assert_eq!(released.string_offsets, [0.0; 3]);
        assert!(released.offset_y < 0.0);
    }
}
