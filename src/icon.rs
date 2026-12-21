//! The app icon (docs/logo/aeraki-icon.svg), drawn in code so the window and
//! Dock can show it without an image decoder: a honey-wood pipe with finger
//! holes lying across a dark walnut tile, and amber breath curling off its
//! mouthpiece.

use std::f32::consts::TAU;

/// The pipe: from its foot to its mouthpiece, and its radius.
const FOOT: (f32, f32) = (112.0, 400.0);
const MOUTH: (f32, f32) = (370.0, 142.0);
const RADIUS: f32 = 30.0;
/// Finger holes, as positions along the pipe (0 = foot, 1 = mouth).
const HOLES: [f32; 6] = [0.16, 0.27, 0.38, 0.52, 0.63, 0.74];
/// The embouchure hole, near the mouthpiece.
const EMBOUCHURE: f32 = 0.9;
/// Breath: (start t along the curve, amplitude, stroke width, alpha).
const BREATH: [(f32, f32, f32, f32); 3] = [
    (0.0, 16.0, 9.0, 1.0),
    (0.35, 12.0, 7.0, 0.75),
    (0.7, 9.0, 5.5, 0.5),
];

/// Distance from `p` to the segment `a`–`b`, and where along it (0..1).
fn segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - cx).hypot(p.1 - cy), t)
}

/// The icon as `n`×`n` straight-alpha RGBA.
pub fn rgba(n: u32) -> Vec<u8> {
    let k = 512.0 / n as f32; // icon units per pixel
    let cov = |d: f32| (0.5 - d / k).clamp(0.0, 1.0);
    let hex = |c: u32| [(c >> 16) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32];
    let lerp = |a: [f32; 3], b: [f32; 3], t: f32| {
        [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
    };
    let along = |t: f32| {
        (
            FOOT.0 + (MOUTH.0 - FOOT.0) * t,
            FOOT.1 + (MOUTH.1 - FOOT.1) * t,
        )
    };
    // the pipe's direction and its normal (pointing up-left)
    let len = (MOUTH.0 - FOOT.0).hypot(MOUTH.1 - FOOT.1);
    let dir = ((MOUTH.0 - FOOT.0) / len, (MOUTH.1 - FOOT.1) / len);
    let normal = (dir.1, -dir.0);

    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for py in 0..n {
        for px in 0..n {
            let p = ((px as f32 + 0.5) * k, (py as f32 + 0.5) * k);
            let (x, y) = p;
            // rounded square, 16..496 with corner radius 108
            let (qx, qy) = ((x - 256.0).abs() - 132.0, (y - 256.0).abs() - 132.0);
            let sq = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 108.0;
            let mut c = lerp(hex(0x3A2718), hex(0x140D08), (y - 16.0) / 480.0);
            // a warm lamp glow behind the pipe
            let glow = (-((x - 250.0) / 200.0).powi(2) - ((y - 270.0) / 170.0).powi(2)).exp();
            c = lerp(c, hex(0x6B3F17), 0.5 * glow);
            // rim highlight
            c = lerp(c, hex(0xC69F60), 0.35 * cov((sq + 1.5).abs() - 1.0));

            // the pipe's shadow, then the pipe
            let (ds, _) = segment((x - 10.0, y - 14.0), FOOT, MOUTH);
            c = lerp(c, hex(0x0A0604), 0.55 * (1.0 - ((ds - RADIUS) / 18.0).clamp(0.0, 1.0)));
            let (d, t) = segment(p, FOOT, MOUTH);
            let body = cov(d - RADIUS);
            if body > 0.0 {
                // across the pipe: -1 (upper edge) .. 1 (lower edge)
                let across = ((x - along(t).0) * normal.0 + (y - along(t).1) * normal.1) / RADIUS;
                let shade = 1.0 - 0.5 * (across * 0.5 + 0.5).powf(1.5);
                let mut wood = lerp(hex(0x7A4E22), hex(0xE2B877), shade);
                // grain: fine lengthwise streaks
                let grain = ((across * 9.0 + (t * 3.0).sin()) * TAU).sin() * 0.06;
                wood = wood.map(|v| v * (1.0 + grain));
                // a specular streak along the top
                let spec = (-((across + 0.45) / 0.18).powi(2)).exp();
                wood = lerp(wood, hex(0xFFF0D0), 0.45 * spec);
                // brass rings at the foot and below the mouthpiece
                for ring in [0.06, 0.82] {
                    let r = ((t - ring) * len).abs() - 7.0;
                    wood = lerp(wood, lerp(hex(0x8A6A2A), hex(0xF2D58A), shade), cov(r));
                }
                // finger holes and the embouchure hole
                for (i, h) in HOLES.iter().chain([&EMBOUCHURE]).enumerate() {
                    let centre = along(*h);
                    let r = if i == HOLES.len() { 11.0 } else { 9.5 };
                    let dh = (x - centre.0).hypot(y - centre.1) - r;
                    wood = lerp(wood, hex(0x1A0F07), cov(dh));
                    wood = lerp(wood, hex(0x5A3A1A), 0.6 * cov((dh + 1.5).abs() - 1.2));
                }
                c = lerp(c, wood, body);
            }

            // breath leaving the mouthpiece: three wavy amber strands
            let start = along(0.97);
            for (phase, amp, w, alpha) in BREATH {
                // the strand runs up and to the right of the mouth
                let (bx, by) = (x - start.0, y - start.1);
                let s = bx * 0.8 - by * 0.6; // distance along the strand's direction
                if !(10.0..130.0).contains(&s) {
                    continue;
                }
                let off = bx * 0.6 + by * 0.8; // across it
                let curve = amp * ((s / 46.0 + phase) * TAU).sin() * (s / 130.0);
                let d = (off - curve - (phase - 0.35) * 34.0).abs() - w * 0.5;
                let fade = (1.0 - (s - 10.0) / 120.0).clamp(0.0, 1.0) * alpha;
                let soft = (-(d.max(0.0) / 10.0).powi(2)).exp() * (1.0 - cov(d));
                c = lerp(c, hex(0xFF9600), fade * 0.35 * soft);
                c = lerp(c, hex(0xFFC060), fade * cov(d));
            }
            let a = cov(sq);
            out.extend_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, (a * 255.0) as u8]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_has_the_right_size_and_transparent_corners() {
        let px = super::rgba(64);
        assert_eq!(px.len(), 64 * 64 * 4);
        assert_eq!(px[3], 0);
        let centre = (32 * 64 + 32) * 4;
        assert_eq!(px[centre + 3], 255);
    }
}
