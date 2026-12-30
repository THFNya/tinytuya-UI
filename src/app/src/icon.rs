//! Procedurally drawn TinyTuya UI icon: a warm orange/red rounded square with
//! a white smart-home outline (house) and a local network/circuit hub inside.
//! The same geometry is mirrored in `tools/scripts/make-icon.py` for the .ico.

const AA_SCALE: f32 = 1.0;

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 0.0 { clamp01((wx * vx + wy * vy) / len2) } else { 0.0 };
    let cx = ax + vx * t;
    let cy = ay + vy * t;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

fn dist_to_polyline(px: f32, py: f32, pts: &[(f32, f32)], closed: bool) -> f32 {
    let mut best = f32::MAX;
    let n = pts.len();
    let edges = if closed { n } else { n.saturating_sub(1) };
    for i in 0..edges {
        let (ax, ay) = pts[i];
        let (bx, by) = pts[(i + 1) % n];
        best = best.min(dist_to_segment(px, py, ax, ay, bx, by));
    }
    best
}

/// Stroke coverage for a line of half-width `half`.
fn stroke_cov(px: f32, py: f32, pts: &[(f32, f32)], closed: bool, half: f32, aa: f32) -> f32 {
    let d = dist_to_polyline(px, py, pts, closed);
    clamp01(0.5 + (half - d) / aa)
}

fn circle_cov(px: f32, py: f32, cx: f32, cy: f32, r: f32, aa: f32) -> f32 {
    let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
    clamp01(0.5 + (r - d) / aa)
}

/// Returns tightly packed RGBA pixels plus dimensions.
pub fn rgba_icon(size: u32) -> (Vec<u8>, u32, u32) {
    let s = size as f32;
    let aa = AA_SCALE / s;
    // Slightly thicker strokes on very small sizes so the icon stays readable.
    let boost = if size <= 20 {
        0.010
    } else if size <= 32 {
        0.005
    } else {
        0.0
    };

    let house = [
        (0.50, 0.185),
        (0.18, 0.445),
        (0.18, 0.805),
        (0.82, 0.805),
        (0.82, 0.445),
    ];
    let hub = (0.50, 0.535);
    let left = (0.30, 0.535);
    let right = (0.70, 0.535);
    let bottom = (0.50, 0.705);
    let house_half = 0.032 + boost;
    let line_half = 0.025 + boost * 0.7;
    let hub_r = 0.078 + boost * 0.5;
    let leaf_r = 0.050 + boost * 0.5;

    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for py in 0..size {
        for px in 0..size {
            let x = (px as f32 + 0.5) / s;
            let y = (py as f32 + 0.5) / s;

            // Rounded square background.
            let radius = 0.235;
            let qx = (x - 0.5).abs() - (0.5 - radius);
            let qy = (y - 0.5).abs() - (0.5 - radius);
            let sd = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
            let bg_cov = clamp01(0.5 - sd / aa);
            if bg_cov <= 0.0 {
                continue;
            }

            // Warm orange -> red gradient with a soft top-left highlight.
            let t = clamp01(x * 0.30 + y * 0.70);
            let mut r = mix(255.0, 226.0, t);
            let mut g = mix(181.0, 50.0, t);
            let mut b = mix(40.0, 45.0, t);
            let hl = clamp01(1.0 - ((x - 0.32).powi(2) + (y - 0.16).powi(2)).sqrt() / 0.55) * 0.10;
            r = mix(r, 255.0, hl);
            g = mix(g, 255.0, hl);
            b = mix(b, 255.0, hl);

            // White smart-home / circuit artwork.
            let mut white = stroke_cov(x, y, &house, true, house_half, aa);
            for (target, r_node) in [(left, leaf_r), (right, leaf_r), (bottom, leaf_r)] {
                white = white.max(stroke_cov(x, y, &[hub, target], false, line_half, aa));
                white = white.max(circle_cov(x, y, target.0, target.1, r_node, aa));
            }
            white = white.max(circle_cov(x, y, hub.0, hub.1, hub_r, aa));

            let cr = mix(r, 255.0, white);
            let cg = mix(g, 255.0, white);
            let cb = mix(b, 255.0, white);
            let idx = ((py * size + px) * 4) as usize;
            rgba[idx] = cr.round().clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = cg.round().clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = cb.round().clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = (bg_cov * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    (rgba, size, size)
}

pub fn app_icon() -> egui::IconData {
    let (rgba, width, height) = rgba_icon(128);
    egui::IconData { rgba, width, height }
}
