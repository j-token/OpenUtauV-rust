//! `Roflofic/RofloficEffects.cs`: the rainbow colours of notes, phonemes and keys, whose hue
//! turns 0.012 every 33 ms, and the orbit of the notes on playback.

use std::sync::LazyLock;
use std::time::Instant;

use gpui::Rgba;
use openutau_core::util::preferences;

const HUE_STEPS: i32 = 256;
/// `Timer.Interval`.
pub const FRAME_MS: u64 = 33;
const PHASE_PER_FRAME: f64 = 0.012;

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// `RainbowEnabled`: the preference, off in low performance mode.
pub fn enabled() -> bool {
    let prefs = preferences::get();
    prefs.show_rainbow_effect && !prefs.low_performance_mode
}

fn phase() -> f64 {
    let frames = (START.elapsed().as_millis() as u64 / FRAME_MS) as f64;
    (frames * PHASE_PER_FRAME) % 1.0
}

fn quantized_hue(seed: f64, phase: f64) -> i32 {
    let h = ((seed + phase) % 1.0 + 1.0) % 1.0;
    (h * HUE_STEPS as f64) as i32 % HUE_STEPS
}

fn color_of(h: f64, alpha: u8) -> Rgba {
    let h6 = h * 6.0;
    let sector = h6.floor() as i32;
    let f = h6 - sector as f64;
    let to_byte = |v: f64| (v * 255.0).round() as u8;
    let (r, g, b) = match sector {
        0 => (255, to_byte(f), 0),
        1 => (to_byte(1.0 - f), 255, 0),
        2 => (0, 255, to_byte(f)),
        3 => (0, to_byte(1.0 - f), 255),
        4 => (to_byte(f), 0, 255),
        _ => (255, 0, to_byte(1.0 - f)),
    };
    crate::theme::argb(alpha, r, g, b)
}

/// `Brush` and `Pen`: the colour of a seed at the current phase.
pub fn color(seed: f64, alpha: u8) -> Rgba {
    color_of(quantized_hue(seed, phase()) as f64 / HUE_STEPS as f64, alpha)
}

/// `Gradient`: the left and right stops of a horizontal gradient around a seed.
pub fn gradient(seed: f64, alpha: u8) -> (Rgba, Rgba) {
    let phase = phase();
    let stop = |seed: f64| color_of(quantized_hue(seed, phase) as f64 / HUE_STEPS as f64, alpha);
    (stop(seed - 0.08), stop(seed + 0.08))
}

/// `OrbitOffset`.
pub fn orbit_offset(note_position: f64, elapsed: f64, track_height: f64) -> (f64, f64) {
    let radius = 22f64.min(track_height * 0.45);
    let angle = elapsed * std::f64::consts::PI * 8.0 + note_position * 0.021;
    (angle.cos() * radius, angle.sin() * radius)
}

/// The angle of `OrbitRotation`, in radians.
pub fn orbit_angle(note_position: f64, elapsed: f64) -> f64 {
    elapsed * std::f64::consts::PI * 12.0 + note_position * 0.031
}

/// The corners of a rectangle turned about its centre.
pub fn rotated_rect(x: f32, y: f32, w: f32, h: f32, angle: f64) -> Vec<(f32, f32)> {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (sin, cos) = (angle.sin() as f32, angle.cos() as f32);
    [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
        .into_iter()
        .map(|(px, py)| {
            let (dx, dy) = (px - cx, py - cy);
            (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hue_wheel_runs_red_yellow_green_cyan_blue_magenta() {
        let rgb = |h: f64| {
            let c = color_of(h, 255);
            ((c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.b * 255.0).round() as u8)
        };
        assert_eq!(rgb(0.0), (255, 0, 0));
        assert_eq!(rgb(1.0 / 6.0), (0xFF, 0xFF, 0));
        assert_eq!(rgb(2.0 / 6.0), (0, 0xFF, 0));
        assert_eq!(rgb(0.5), (0, 0xFF, 0xFF));
        assert_eq!(rgb(4.0 / 6.0), (0, 0, 0xFF));
        assert_eq!(rgb(5.0 / 6.0), (0xFF, 0, 0xFF));
    }

    #[test]
    fn the_orbit_stays_within_its_radius() {
        let (x, y) = orbit_offset(480.0, 0.3, 20.0);
        assert!(((x * x + y * y).sqrt() - 9.0).abs() < 1e-9);
        let (x, y) = orbit_offset(0.0, 0.0, 100.0);
        assert!((x - 22.0).abs() < 1e-9 && y.abs() < 1e-9);
    }
}
