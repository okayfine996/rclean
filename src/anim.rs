use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const BRAILLE_SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const RADAR_FRAMES: [&str; 4] = ["◐", "◓", "◑", "◒"];
const SPARKLE_FRAMES: [&str; 4] = ["✦", "✧", "⋆", "✧"];

/// Returns a Braille spinner glyph for the given animation tick.
pub fn spinner_frame(tick: u64) -> &'static str {
    BRAILLE_SPINNER[(tick as usize) % BRAILLE_SPINNER.len()]
}

/// Returns a rotating radar dot glyph for active header status.
pub fn radar_frame(tick: u64) -> &'static str {
    RADAR_FRAMES[(tick as usize) % RADAR_FRAMES.len()]
}

/// Returns a subtle sparkle glyph for completion summaries.
pub fn sparkle_frame(tick: u64) -> &'static str {
    SPARKLE_FRAMES[(tick as usize) % SPARKLE_FRAMES.len()]
}

/// Renders a sleek sweeping hairline shimmer bar of exact character width `width`.
pub fn indeterminate_bar(tick: u64, width: usize) -> String {
    if width == 0 {
        return String::new();
    }

    let segment_len = (width / 4).clamp(2, 6).min(width);
    let cycle = width + segment_len;
    let pos = (tick as usize) % cycle;
    let start = pos as isize - segment_len as isize;
    let end = pos as isize;

    let mut out = String::with_capacity(width * 3);
    for i in 0..width {
        let idx = i as isize;
        if idx >= start && idx < end {
            if idx == end - 1 && end < width as isize {
                out.push('╸');
            } else {
                out.push('━');
            }
        } else {
            out.push('─');
        }
    }
    out
}

/// Renders a hairline progress bar of exact character width `width`.
pub fn smooth_progress_bar(ratio: f64, width: usize) -> String {
    if width == 0 {
        return String::new();
    }

    let clamped = ratio.clamp(0.0, 1.0);
    let filled = (clamped * width as f64).round() as usize;
    let mut out = String::with_capacity(width * 3);
    for i in 0..width {
        if i < filled {
            if i + 1 == filled && filled < width {
                out.push('╸');
            } else {
                out.push('━');
            }
        } else {
            out.push('─');
        }
    }
    out
}

/// Smoothly interpolates a numeric counter (such as bytes) using cubic ease-out.
#[derive(Debug, Clone)]
pub struct AnimatedValue {
    start: u64,
    target: u64,
    started_at: Instant,
    duration: Duration,
}

impl AnimatedValue {
    /// Creates a new counter initialized at `initial` with the default 220ms transition.
    pub fn new(initial: u64) -> Self {
        Self::with_duration(initial, Duration::from_millis(220))
    }

    /// Creates a new counter with a custom transition duration.
    pub fn with_duration(initial: u64, duration: Duration) -> Self {
        Self {
            start: initial,
            target: initial,
            started_at: Instant::now(),
            duration,
        }
    }

    /// Starts animating from the current interpolated value toward `new_target`.
    pub fn set_target(&mut self, new_target: u64, now: Instant) {
        if new_target == self.target {
            return;
        }
        self.start = self.value(now);
        self.target = new_target;
        self.started_at = now;
    }

    /// Immediately jumps to `value` with no transition.
    pub fn snap(&mut self, value: u64) {
        self.start = value;
        self.target = value;
        self.started_at = Instant::now();
    }

    /// Returns the eased value at `now`.
    pub fn value(&self, now: Instant) -> u64 {
        if self.start == self.target || self.duration.is_zero() {
            return self.target;
        }
        let elapsed = now.saturating_duration_since(self.started_at);
        if elapsed >= self.duration {
            return self.target;
        }

        let t = (elapsed.as_secs_f64() / self.duration.as_secs_f64()).clamp(0.0, 1.0);
        // Cubic ease-out: fast responsive launch, gentle settle.
        let eased = 1.0 - (1.0 - t).powi(3);
        let start = self.start as f64;
        let target = self.target as f64;
        (start + (target - start) * eased).round().max(0.0) as u64
    }

    /// Returns `true` if the transition is still in progress at `now`.
    pub fn is_animating(&self, now: Instant) -> bool {
        self.start != self.target && now.saturating_duration_since(self.started_at) < self.duration
    }
}

/// Tracks a brief tactile highlight flash for a keyed path (e.g. checkbox toggle).
#[derive(Debug, Clone)]
pub struct FlashTimer {
    key: Option<PathBuf>,
    started_at: Instant,
    duration: Duration,
}

impl Default for FlashTimer {
    fn default() -> Self {
        Self::new(Duration::from_millis(180))
    }
}

impl FlashTimer {
    pub fn new(duration: Duration) -> Self {
        Self {
            key: None,
            started_at: Instant::now(),
            duration,
        }
    }

    pub fn trigger(&mut self, key: PathBuf, now: Instant) {
        self.key = Some(key);
        self.started_at = now;
    }

    pub fn is_active(&self, path: &Path, now: Instant) -> bool {
        self.key.as_deref() == Some(path)
            && now.saturating_duration_since(self.started_at) < self.duration
    }

    pub fn any_active(&self, now: Instant) -> bool {
        self.key.is_some() && now.saturating_duration_since(self.started_at) < self.duration
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_spinner_radar_and_sparkle_frames() {
        assert_eq!(spinner_frame(0), "⠋");
        assert_eq!(spinner_frame(10), "⠋");
        assert_eq!(radar_frame(0), "◐");
        assert_eq!(radar_frame(4), "◐");
        assert_eq!(sparkle_frame(0), "✦");
        assert_eq!(sparkle_frame(4), "✦");
    }

    #[test]
    fn renders_fixed_width_bars() {
        for tick in 0..24 {
            let bar = indeterminate_bar(tick, 18);
            assert_eq!(bar.chars().count(), 18);
        }
        assert_eq!(indeterminate_bar(0, 0), "");

        let empty = smooth_progress_bar(0.0, 12);
        let half = smooth_progress_bar(0.5, 12);
        let full = smooth_progress_bar(1.0, 12);
        assert_eq!(empty.chars().count(), 12);
        assert_eq!(half.chars().count(), 12);
        assert_eq!(full.chars().count(), 12);
        assert!(empty.chars().all(|c| c == '─'));
        assert!(full.chars().all(|c| c == '━'));
    }

    #[test]
    fn interpolates_animated_value_with_ease_out() {
        let t0 = Instant::now();
        let mut val = AnimatedValue::with_duration(0, Duration::from_millis(200));
        val.set_target(1000, t0);

        assert_eq!(val.value(t0), 0);
        assert!(val.is_animating(t0));

        let mid = val.value(t0 + Duration::from_millis(100));
        // Cubic ease-out at t=0.5 => 1 - 0.125 = 0.875 => ~875.
        assert!(mid > 800 && mid < 950, "mid was {mid}");
        assert!(val.is_animating(t0 + Duration::from_millis(100)));

        let done = t0 + Duration::from_millis(250);
        assert_eq!(val.value(done), 1000);
        assert!(!val.is_animating(done));

        val.snap(42);
        assert_eq!(val.value(done), 42);
        assert!(!val.is_animating(done));
    }

    #[test]
    fn flash_timer_expires_after_duration() {
        let t0 = Instant::now();
        let mut flash = FlashTimer::new(Duration::from_millis(150));
        let p = PathBuf::from("/tmp/proj/target");

        assert!(!flash.is_active(&p, t0));
        flash.trigger(p.clone(), t0);
        assert!(flash.is_active(&p, t0 + Duration::from_millis(50)));
        assert!(flash.any_active(t0 + Duration::from_millis(50)));
        assert!(!flash.is_active(Path::new("/tmp/other/target"), t0));
        assert!(!flash.is_active(&p, t0 + Duration::from_millis(200)));
        assert!(!flash.any_active(t0 + Duration::from_millis(200)));
    }
}
