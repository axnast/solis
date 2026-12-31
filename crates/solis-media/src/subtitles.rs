//! Subtitle support: SRT/VTT parsing, writing, and rendering onto frames.

use solis_image::Surface;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleCue {
    pub index: u32,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

pub fn parse_srt_time(s: &str) -> Option<u64> {
    // HH:MM:SS,mmm or HH:MM:SS.mmm
    let s = s.trim().replace('.', ",");
    let (hms, ms) = s.split_once(',')?;
    let mut parts = hms.split(':');
    let h: u64 = parts.next()?.trim().parse().ok()?;
    let m: u64 = parts.next()?.trim().parse().ok()?;
    let sec: u64 = parts.next()?.trim().parse().ok()?;
    let milli: u64 = ms.trim().parse().ok()?;
    Some(((h * 60 + m) * 60 + sec) * 1000 + milli)
}

pub fn format_srt_time(ms: u64) -> String {
    let milli = ms % 1000;
    let total_s = ms / 1000;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    format!("{:02}:{:02}:{:02},{:03}", h, m, s, milli)
}

pub fn parse_srt(text: &str) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    let normalized = text.replace("\r\n", "\n");
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.len() < 2 {
            continue;
        }
        let (idx, time_line_idx) = if let Ok(i) = lines[0].trim().parse::<u32>() {
            (i, 1)
        } else {
            (cues.len() as u32 + 1, 0)
        };
        if lines.len() <= time_line_idx {
            continue;
        }
        let Some((a, b)) = lines[time_line_idx].split_once("-->") else {
            continue;
        };
        let (Some(start), Some(end)) = (parse_srt_time(a), parse_srt_time(b)) else {
            continue;
        };
        let text = lines[time_line_idx + 1..].join("\n");
        if !text.is_empty() {
            cues.push(SubtitleCue {
                index: idx,
                start_ms: start,
                end_ms: end,
                text,
            });
        }
    }
    cues
}

pub fn write_srt(cues: &[SubtitleCue]) -> String {
    let mut out = String::new();
    for (i, c) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            format_srt_time(c.start_ms),
            format_srt_time(c.end_ms),
            c.text
        ));
    }
    out
}

pub fn load_srt(path: &Path) -> Vec<SubtitleCue> {
    std::fs::read_to_string(path)
        .map(|s| parse_srt(&s))
        .unwrap_or_default()
}

/// Find the active cue text at time `t_secs`.
pub fn active_cue(cues: &[SubtitleCue], t_secs: f64) -> Option<&SubtitleCue> {
    let ms = (t_secs * 1000.0).max(0.0) as u64;
    cues.iter().find(|c| ms >= c.start_ms && ms <= c.end_ms)
}

/// Burn simple subtitles onto a frame using a built-in 5×7 bitmap font (pure Rust,
/// no font dependency). Supports ASCII printable characters.
pub fn burn_subtitle(surface: &mut Surface, text: &str, scale: u32) {
    let scale = scale.max(1);
    let lines: Vec<&str> = text.lines().collect();
    let char_w = 6 * scale;
    let char_h = 8 * scale;
    let line_gap = 2 * scale;
    let total_h = lines.len() as u32 * char_h + (lines.len().saturating_sub(1)) as u32 * line_gap;
    let mut y = surface.height.saturating_sub(total_h + 12 * scale);
    for line in lines {
        let line_w = line.chars().count() as u32 * char_w;
        let mut x = surface.width.saturating_sub(line_w) / 2;
        for ch in line.chars() {
            draw_glyph(surface, ch, x, y, scale);
            x += char_w;
        }
        y += char_h + line_gap;
    }
}

/// Minimal 5x7 pixel glyphs for ASCII (bit 0 = top-left).
fn glyph_rows(ch: char) -> [u8; 7] {
    // Each row is 5 bits (MSB = leftmost).
    match ch.to_ascii_uppercase() {
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
        'D' => [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        ' ' => [0; 7],
        '.' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        ',' => [0, 0, 0, 0, 0, 0b00110, 0b01100],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100],
        '?' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00100, 0, 0b00100],
        '-' => [0, 0, 0, 0b11111, 0, 0, 0],
        ':' => [0, 0b00100, 0b00100, 0, 0b00100, 0b00100, 0],
        '\'' => [0b00100, 0b00100, 0b01000, 0, 0, 0, 0],
        '"' => [0b01010, 0b01010, 0, 0, 0, 0, 0],
        '/' => [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
        _ => [0b01110, 0b10001, 0b00001, 0b00110, 0b00100, 0, 0b00100],
    }
}

fn draw_glyph(surface: &mut Surface, ch: char, x: u32, y: u32, scale: u32) {
    let rows = glyph_rows(ch);
    for (ry, bits) in rows.iter().enumerate() {
        for rx in 0..5u32 {
            if (bits >> (4 - rx)) & 1 == 1 {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = x + rx * scale + dx;
                        let py = y + ry as u32 * scale + dy;
                        if px < surface.width && py < surface.height {
                            surface.set(px, py, solis_color::Rgba8::WHITE);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srt_roundtrip() {
        let s = "1\n00:00:01,000 --> 00:00:02,500\nHello world\n\n2\n00:00:03,000 --> 00:00:04,000\nLine A\nLine B\n\n";
        let cues = parse_srt(s);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start_ms, 1000);
        assert_eq!(cues[0].end_ms, 2500);
        assert_eq!(cues[0].text, "Hello world");
        assert_eq!(cues[1].text, "Line A\nLine B");
        let out = write_srt(&cues);
        let back = parse_srt(&out);
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].text, "Line A\nLine B");
    }

    #[test]
    fn active_cue_lookup() {
        let cues = vec![SubtitleCue {
            index: 1,
            start_ms: 1000,
            end_ms: 2000,
            text: "hi".into(),
        }];
        assert!(active_cue(&cues, 1.5).is_some());
        assert!(active_cue(&cues, 2.5).is_none());
    }

    #[test]
    fn burn_writes_pixels() {
        let mut s = Surface::new(200, 40);
        burn_subtitle(&mut s, "HI", 2);
        let white = s
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 200)
            .count();
        assert!(white > 10);
    }
}
