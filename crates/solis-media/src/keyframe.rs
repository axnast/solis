//! Keyframe interpolation for animatable properties.

use crate::timeline::Keyframe;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    Linear,
    Hold,
    EaseIn,
    EaseOut,
    EaseInOut,
}

impl Easing {
    pub fn from_name(s: &str) -> Self {
        match s {
            "hold" => Easing::Hold,
            "ease_in" => Easing::EaseIn,
            "ease_out" => Easing::EaseOut,
            "ease_in_out" => Easing::EaseInOut,
            _ => Easing::Linear,
        }
    }
    pub fn apply(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::Hold => 0.0,
            Easing::EaseIn => t * t,
            Easing::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Easing::EaseInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            }
        }
    }
}

/// Evaluate the value of a property at time `t`, returning `default` if no keys exist.
pub fn eval_property(keys: &[Keyframe], property: &str, t: f64, default: f32) -> f32 {
    let mut relevant: Vec<&Keyframe> = keys.iter().filter(|k| k.property == property).collect();
    if relevant.is_empty() {
        return default;
    }
    relevant.sort_by(|a, b| {
        a.time
            .partial_cmp(&b.time)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if t <= relevant[0].time {
        return relevant[0].value;
    }
    if t >= relevant[relevant.len() - 1].time {
        return relevant[relevant.len() - 1].value;
    }
    for w in relevant.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t >= a.time && t <= b.time {
            let span = (b.time - a.time).max(1e-9);
            let raw = ((t - a.time) / span) as f32;
            let eased = Easing::from_name(&a.interp).apply(raw);
            return a.value + (b.value - a.value) * eased;
        }
    }
    relevant.last().unwrap().value
}

/// Evaluate a speed ramp (piecewise linear in time).
pub fn eval_speed_ramp(ramp: &[(f64, f64)], t: f64) -> f64 {
    if ramp.is_empty() {
        return 1.0;
    }
    let mut sorted = ramp.to_vec();
    sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    if t <= sorted[0].0 {
        return sorted[0].1;
    }
    for w in sorted.windows(2) {
        if t >= w[0].0 && t <= w[1].0 {
            let span = (w[1].0 - w[0].0).max(1e-9);
            let f = (t - w[0].0) / span;
            return w[0].1 + (w[1].1 - w[0].1) * f;
        }
    }
    sorted.last().unwrap().1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kf(prop: &str, time: f64, value: f32, interp: &str) -> Keyframe {
        Keyframe {
            property: prop.into(),
            time,
            value,
            interp: interp.into(),
        }
    }

    #[test]
    fn linear_interpolation() {
        let keys = vec![
            kf("opacity", 0.0, 0.0, "linear"),
            kf("opacity", 2.0, 1.0, "linear"),
        ];
        assert!((eval_property(&keys, "opacity", 1.0, 0.5) - 0.5).abs() < 1e-5);
    }
    #[test]
    fn hold_stays() {
        let keys = vec![kf("x", 0.0, 0.0, "hold"), kf("x", 1.0, 10.0, "linear")];
        assert_eq!(eval_property(&keys, "x", 0.5, 0.0), 0.0);
    }
    #[test]
    fn clamps_outside_range() {
        let keys = vec![kf("x", 1.0, 5.0, "linear"), kf("x", 2.0, 9.0, "linear")];
        assert_eq!(eval_property(&keys, "x", 0.0, 0.0), 5.0);
        assert_eq!(eval_property(&keys, "x", 5.0, 0.0), 9.0);
    }
    #[test]
    fn missing_property_returns_default() {
        let keys = vec![kf("x", 0.0, 1.0, "linear")];
        assert_eq!(eval_property(&keys, "y", 0.5, 42.0), 42.0);
    }
}
