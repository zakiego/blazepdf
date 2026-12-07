//! Sine, cosine and tangent from + - * / alone, for the generators.
//!
//! The math library's `sin`, `cos` and `tan` differ by a last bit between
//! platforms, and a generator that calls them draws other pages on Linux
//! than on macOS, so its fingerprint can't match the baseline everywhere.
//! These use a fixed Taylor series in f64: IEEE addition, subtraction,
//! multiplication and division round the same on every platform, and Rust
//! never fuses them, so the result is the same bits everywhere.

/// The largest angle, in radians, the series is used for: the generators
/// turn text by a few degrees. At this size 12 terms are exact to f64.
const MAX: f64 = 0.8;

/// (sin x, cos x) for |x| <= 0.8 radians, rounded to f32.
pub fn sin_cos(x: f32) -> (f32, f32) {
    let (s, c) = sin_cos64(f64::from(x));
    (s as f32, c as f32)
}

/// tan x for |x| <= 0.8 radians, rounded to f32.
pub fn tan(x: f32) -> f32 {
    let (s, c) = sin_cos64(f64::from(x));
    (s / c) as f32
}

fn sin_cos64(x: f64) -> (f64, f64) {
    assert!(
        x.abs() <= MAX,
        "trig: {x} radians is outside the series' range"
    );
    let x2 = x * x;
    // terms x^(2k+1)/(2k+1)! and x^(2k)/(2k)!, smallest last, summed from the end
    let (mut st, mut ct) = ([0.0f64; 12], [0.0f64; 12]);
    let (mut s, mut c) = (x, 1.0f64);
    for k in 0..12 {
        st[k] = s;
        ct[k] = c;
        let n = (2 * k) as f64;
        s = -s * x2 / ((n + 2.0) * (n + 3.0));
        c = -c * x2 / ((n + 1.0) * (n + 2.0));
    }
    let sum = |t: &[f64; 12]| t.iter().rev().fold(0.0f64, |a, &b| a + b);
    (sum(&st), sum(&ct))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Within an f32 rounding step of the math library.
    #[test]
    fn close_to_the_math_library() {
        for i in -300..=300 {
            let x = (i as f32 * 0.01).to_radians();
            let (s, c) = sin_cos(x);
            let (ws, wc) = (f64::from(x).sin(), f64::from(x).cos());
            assert!((f64::from(s) - ws).abs() <= 1e-7, "sin {x}");
            assert!((f64::from(c) - wc).abs() <= 1e-7, "cos {x}");
            assert!((f64::from(tan(x)) - ws / wc).abs() <= 1e-7, "tan {x}");
        }
    }

    /// The bits are pinned: a change here changes scan-skew's pages.
    #[test]
    fn bits_are_pinned() {
        let got: Vec<(u32, u32, u32)> = [0.15f32, -1.0, 2.0, 3.0]
            .iter()
            .map(|d| {
                let x = d.to_radians();
                let (s, c) = sin_cos(x);
                (s.to_bits(), c.to_bits(), tan(x).to_bits())
            })
            .collect();
        assert_eq!(got, PINNED);
    }

    /// (sin, cos, tan) at 0.15, -1, 2 and 3 degrees.
    const PINNED: [(u32, u32, u32); 4] = [
        (0x3b2b_9299, 0x3f7f_ffc7, 0x3b2b_92c0),
        (0xbc8e_f859, 0x3f7f_f605, 0xbc8e_fded),
        (0x3d0e_f2c6, 0x3f7f_d814, 0x3d0f_0915),
        (0x3d56_5e3b, 0x3f7f_a62f, 0x3d56_a98b),
    ];
}
