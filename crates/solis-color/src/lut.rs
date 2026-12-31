//! 3D LUT (.cube) parsing and trilinear interpolation for video grading and image proofing.

use std::path::Path;

#[derive(Debug, Clone)]
pub struct Lut3d {
    pub size: usize,
    /// Linear or encoded RGB triples depending on `domain_max`.
    pub data: Vec<[f32; 3]>,
    pub title: String,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
}

impl Lut3d {
    pub fn identity(size: usize) -> Self {
        let mut data = Vec::with_capacity(size * size * size);
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    data.push([
                        r as f32 / (size - 1) as f32,
                        g as f32 / (size - 1) as f32,
                        b as f32 / (size - 1) as f32,
                    ]);
                }
            }
        }
        Self {
            size,
            data,
            title: "Solis Identity".into(),
            domain_min: [0.0; 3],
            domain_max: [1.0; 3],
        }
    }

    /// Parse Adobe `.cube` LUT text.
    pub fn parse(text: &str) -> crate::Result<Self> {
        let mut size = 0usize;
        let mut title = String::new();
        let mut dmin = [0.0f32; 3];
        let mut dmax = [1.0f32; 3];
        let mut data: Vec<[f32; 3]> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut it = line.split_whitespace();
            match it.next() {
                Some("TITLE") => {
                    title = line
                        .trim_start_matches("TITLE")
                        .trim()
                        .trim_matches('"')
                        .to_string();
                }
                Some("LUT_3D_SIZE") => {
                    size = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                }
                Some("LUT_1D_SIZE") => {
                    return Err(crate::SolisError::unsupported("1D LUTs are not supported"));
                }
                Some("DOMAIN_MIN") => {
                    for c in dmin.iter_mut() {
                        *c = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                    }
                }
                Some("DOMAIN_MAX") => {
                    for c in dmax.iter_mut() {
                        *c = it.next().and_then(|v| v.parse().ok()).unwrap_or(1.0);
                    }
                }
                Some(first) => {
                    if let Ok(r) = first.parse::<f32>() {
                        let g = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                        let b = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                        data.push([r, g, b]);
                    }
                }
                None => {}
            }
        }
        if size < 2 {
            return Err(crate::SolisError::invalid("invalid LUT_3D_SIZE"));
        }
        if data.len() != size * size * size {
            return Err(crate::SolisError::invalid(format!(
                "LUT entry count {} does not match size^3 {}",
                data.len(),
                size * size * size
            )));
        }
        Ok(Self {
            size,
            data,
            title,
            domain_min: dmin,
            domain_max: dmax,
        })
    }

    pub fn load(path: &Path) -> crate::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::parse(&text)
    }

    /// Write a standard `.cube` file.
    pub fn to_cube_string(&self) -> String {
        let mut s = String::with_capacity(self.data.len() * 24 + 128);
        s.push_str(&format!("TITLE \"{}\"\n", self.title));
        s.push_str(&format!("LUT_3D_SIZE {}\n", self.size));
        s.push_str(&format!(
            "DOMAIN_MIN {:.6} {:.6} {:.6}\n",
            self.domain_min[0], self.domain_min[1], self.domain_min[2]
        ));
        s.push_str(&format!(
            "DOMAIN_MAX {:.6} {:.6} {:.6}\n",
            self.domain_max[0], self.domain_max[1], self.domain_max[2]
        ));
        for e in &self.data {
            s.push_str(&format!("{:.6} {:.6} {:.6}\n", e[0], e[1], e[2]));
        }
        s
    }

    fn at(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        self.data[(b * self.size + g) * self.size + r]
    }

    /// Trilinear interpolation of an encoded RGB value.
    pub fn sample(&self, rgb: [f32; 3]) -> [f32; 3] {
        let n = self.size;
        let norm = |v: f32, i: usize| {
            let d = (self.domain_max[i] - self.domain_min[i]).max(1e-6);
            ((v - self.domain_min[i]) / d).clamp(0.0, 1.0) * (n - 1) as f32
        };
        let p = [norm(rgb[0], 0), norm(rgb[1], 1), norm(rgb[2], 2)];
        let i0 = [
            p[0].floor() as usize,
            p[1].floor() as usize,
            p[2].floor() as usize,
        ];
        let i1 = [
            (i0[0] + 1).min(n - 1),
            (i0[1] + 1).min(n - 1),
            (i0[2] + 1).min(n - 1),
        ];
        let t = [
            p[0] - i0[0] as f32,
            p[1] - i0[1] as f32,
            p[2] - i0[2] as f32,
        ];
        let c000 = self.at(i0[0], i0[1], i0[2]);
        let c100 = self.at(i1[0], i0[1], i0[2]);
        let c010 = self.at(i0[0], i1[1], i0[2]);
        let c110 = self.at(i1[0], i1[1], i0[2]);
        let c001 = self.at(i0[0], i0[1], i1[2]);
        let c101 = self.at(i1[0], i0[1], i1[2]);
        let c011 = self.at(i0[0], i1[1], i1[2]);
        let c111 = self.at(i1[0], i1[1], i1[2]);
        let lerp = |a: [f32; 3], b: [f32; 3], t: f32| {
            [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ]
        };
        let c00 = lerp(c000, c100, t[0]);
        let c10 = lerp(c010, c110, t[0]);
        let c01 = lerp(c001, c101, t[0]);
        let c11 = lerp(c011, c111, t[0]);
        let c0 = lerp(c00, c10, t[1]);
        let c1 = lerp(c01, c11, t[1]);
        lerp(c0, c1, t[2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_is_lossless_interior() {
        let lut = Lut3d::identity(17);
        let c = [0.25, 0.5, 0.75];
        let out = lut.sample(c);
        for i in 0..3 {
            assert!((out[i] - c[i]).abs() < 0.01, "{:?}", out);
        }
    }
    #[test]
    fn cube_roundtrip() {
        let lut = Lut3d::identity(5);
        let txt = lut.to_cube_string();
        let parsed = Lut3d::parse(&txt).unwrap();
        assert_eq!(parsed.size, 5);
        assert_eq!(parsed.data.len(), 125);
    }
}
