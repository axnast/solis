//! Unit conversions for print, screen and video workflows.

pub fn mm_to_px(mm: f64, dpi: f64) -> f64 {
    mm / 25.4 * dpi
}
pub fn px_to_mm(px: f64, dpi: f64) -> f64 {
    px / dpi * 25.4
}
pub fn pt_to_px(pt: f64, dpi: f64) -> f64 {
    pt / 72.0 * dpi
}
pub fn px_to_pt(px: f64, dpi: f64) -> f64 {
    px / dpi * 72.0
}
pub fn inches_to_px(inches: f64, dpi: f64) -> f64 {
    inches * dpi
}
/// Convert an angle in degrees to radians.
pub fn deg_to_rad(d: f64) -> f64 {
    d.to_radians()
}
/// Normalize a timestamp (seconds, float) to SMPTE-style HH:MM:SS:FF.
pub fn format_timecode(seconds: f64, fps: f64) -> String {
    let total_frames = (seconds.max(0.0) * fps).round() as u64;
    let fps_i = fps.max(1.0) as u64;
    let frames = total_frames % fps_i;
    let total_secs = total_frames / fps_i;
    let s = total_secs % 60;
    let m = (total_secs / 60) % 60;
    let h = total_secs / 3600;
    format!("{:02}:{:02}:{:02}:{:02}", h, m, s, frames)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timecode() {
        assert_eq!(format_timecode(1.5, 30.0), "00:00:01:15");
    }
}
