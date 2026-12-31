//! EXIF metadata reading (orientation, camera, exposure, GPS, dates) using `kamadak-exif`.

use solis_core::Result;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default)]
pub struct ImageMeta {
    pub width: u32,
    pub height: u32,
    pub orientation: u32,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<u32>,
    pub exposure_time: Option<String>,
    pub f_number: Option<String>,
    pub focal_length: Option<String>,
    pub date_time: Option<String>,
    pub gps: Option<(f64, f64)>,
    pub software: Option<String>,
    pub color_space: Option<String>,
    /// All raw tag name -> value strings (for the metadata inspector).
    pub all: BTreeMap<String, String>,
}

impl ImageMeta {
    pub fn orientation_label(&self) -> &'static str {
        match self.orientation {
            2 => "Mirrored horizontal",
            3 => "Rotated 180°",
            4 => "Mirrored vertical",
            5 => "Mirrored horizontal + rotated 270°",
            6 => "Rotated 90° CW",
            7 => "Mirrored horizontal + rotated 90°",
            8 => "Rotated 270° CW",
            _ => "Normal",
        }
    }
}

pub fn read_meta(bytes: &[u8]) -> Result<ImageMeta> {
    let mut meta = ImageMeta {
        orientation: 1,
        ..Default::default()
    };
    let exif = match exif::Reader::new().read_from_container(&mut std::io::Cursor::new(bytes)) {
        Ok(e) => e,
        Err(_) => return Ok(meta),
    };
    for field in exif.fields() {
        let tag = field.tag.to_string();
        let value = field.display_value().with_unit(&exif).to_string();
        meta.all.insert(tag.clone(), value.clone());
        let is_ifd0 = matches!(field.ifd_num, exif::In::PRIMARY);
        match field.tag {
            exif::Tag::Orientation => {
                if let exif::Value::Short(v) = &field.value {
                    if let Some(x) = v.first() {
                        meta.orientation = *x as u32;
                    }
                }
            }
            exif::Tag::Make if is_ifd0 => {
                meta.camera_make = Some(value.trim_matches('"').to_string())
            }
            exif::Tag::Model if is_ifd0 => {
                meta.camera_model = Some(value.trim_matches('"').to_string())
            }
            exif::Tag::LensModel => meta.lens = Some(value.trim_matches('"').to_string()),
            exif::Tag::PhotographicSensitivity => {
                if let exif::Value::Short(v) = &field.value {
                    meta.iso = v.first().map(|x| *x as u32);
                }
            }
            exif::Tag::ExposureTime => meta.exposure_time = Some(value.clone()),
            exif::Tag::FNumber => meta.f_number = Some(value.clone()),
            exif::Tag::FocalLength => meta.focal_length = Some(value.clone()),
            exif::Tag::DateTimeOriginal | exif::Tag::DateTime => {
                if meta.date_time.is_none() {
                    meta.date_time = Some(value.clone());
                }
            }
            exif::Tag::Software => meta.software = Some(value.clone()),
            exif::Tag::ColorSpace => meta.color_space = Some(value.clone()),
            _ => {}
        }
    }
    // GPS: latitude/longitude rationals
    let gps_val = |tag: exif::Tag| -> Option<f64> {
        let f = exif.fields().find(|f| f.tag == tag)?;
        let dms: Vec<f64> = match &f.value {
            exif::Value::Rational(r) => r.iter().map(|x| x.to_f64()).collect(),
            exif::Value::SRational(r) => r.iter().map(|x| x.to_f64()).collect(),
            _ => return None,
        };
        if dms.len() >= 3 {
            Some(dms[0] + dms[1] / 60.0 + dms[2] / 3600.0)
        } else {
            None
        }
    };
    if let (Some(lat), Some(lon)) = (
        gps_val(exif::Tag::GPSLatitude),
        gps_val(exif::Tag::GPSLongitude),
    ) {
        meta.gps = Some((lat, lon));
    }
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_exif_defaults() {
        let m = read_meta(b"not an image").unwrap();
        assert_eq!(m.orientation, 1);
    }
}
