//! Smart slicing of very tall (webtoon) pages.
//!
//! Instead of cutting every N pixels, each row gets a "cut cost" (0 inside a flat gutter
//! between two panels, high across artwork or text) and dynamic programming picks the set of
//! cuts with the lowest total cost while keeping slices close to a target height.

use image::RgbaImage;

/// Rows between two cut candidates.
const STEP: usize = 4;
/// Largest luminance jump between neighbouring samples for a row to still count as flat.
const FLAT_JUMP: u8 = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slice {
    pub y: u32,
    pub height: u32,
    /// The whole slice is one flat colour, so a paged reader can skip it.
    pub blank: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Params {
    /// Wanted slice height, as a multiple of the page width.
    pub target_ratio: f32,
    /// Hard upper bound in pixels (GPU texture limit).
    pub max_height: u32,
}

#[derive(Clone, Copy)]
struct Row {
    flat: bool,
    shade: u8,
    energy: f32,
}

fn luma(p: &[u8]) -> u8 {
    ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8
}

fn analyse(img: &RgbaImage) -> Vec<Row> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    // Ignore the outer 3 %: scan borders and frame lines must not hide a gutter.
    let margin = w * 3 / 100;
    let stride = ((w - 2 * margin) / 400).max(1);
    let raw = img.as_raw();
    (0..h)
        .map(|y| {
            let line = &raw[y * w * 4..(y + 1) * w * 4];
            let mut prev = luma(&line[margin * 4..]);
            let (mut jump, mut total, mut sum, mut n) = (0u8, 0u32, 0u32, 0u32);
            for x in (margin..w - margin).step_by(stride) {
                let l = luma(&line[x * 4..]);
                let d = l.abs_diff(prev);
                jump = jump.max(d);
                total += d as u32;
                sum += l as u32;
                n += 1;
                prev = l;
            }
            let n = n.max(1);
            Row { flat: jump <= FLAT_JUMP, shade: (sum / n) as u8, energy: total as f32 / n as f32 / 255.0 }
        })
        .collect()
}

/// Cost of cutting just above row `y`.
fn cut_costs(rows: &[Row]) -> Vec<f32> {
    let h = rows.len();
    let same = |a: usize, b: usize| rows[a].flat && rows[b].flat && rows[a].shade.abs_diff(rows[b].shade) <= 10;
    // Distance to the nearest non-gutter row, from above then from below.
    let mut depth = vec![0u32; h];
    for y in 1..h {
        if same(y, y - 1) {
            depth[y] = depth[y - 1] + 1;
        }
    }
    let mut below = 0;
    for y in (0..h.saturating_sub(1)).rev() {
        below = if same(y, y + 1) { below + 1 } else { 0 };
        depth[y] = depth[y].min(below);
    }
    (0..h)
        .map(|y| {
            if depth[y] > 0 {
                // Deeper inside a gutter is better.
                0.3 / (1.0 + depth[y] as f32)
            } else {
                let around = &rows[y.saturating_sub(3)..(y + 4).min(h)];
                1.0 + 20.0 * around.iter().map(|r| r.energy).fold(0.0, f32::max)
            }
        })
        .collect()
}

fn is_blank(rows: &[Row]) -> bool {
    let Some(first) = rows.first() else { return true };
    rows.iter().all(|r| r.flat && r.shade.abs_diff(first.shade) <= 10)
}

pub fn slice(img: &RgbaImage, params: Params) -> Vec<Slice> {
    let h = img.height() as usize;
    if h == 0 || img.width() == 0 {
        return Vec::new();
    }
    let max_h = params.max_height.max(64) as usize;
    let target = ((img.width() as f32 * params.target_ratio) as usize).clamp(32, max_h);
    if h <= (target + target / 3).min(max_h) {
        return vec![Slice { y: 0, height: h as u32, blank: false }];
    }
    let min_h = (target * 6 / 10).max(STEP * 2);
    let max_len = (target * 145 / 100).min(max_h).max(min_h + STEP);

    let rows = analyse(img);
    let costs = cut_costs(&rows);

    // Candidate cut positions: 0, every STEP rows, and the end of the image.
    let mut at: Vec<usize> = (0..h).step_by(STEP).collect();
    at.push(h);
    let mut best = vec![f32::INFINITY; at.len()];
    let mut from = vec![0usize; at.len()];
    best[0] = 0.0;
    let mut lo = 0;
    for i in 1..at.len() {
        let end = i == at.len() - 1;
        while at[i] - at[lo] > max_len {
            lo += 1;
        }
        for j in lo..i {
            let len = at[i] - at[j];
            // Only the last slice may be shorter than the minimum.
            if len < min_h && !end {
                break;
            }
            let off = (len as f32 - target as f32) / target as f32;
            // A short final slice is normal; only discourage slivers.
            let size = if end && len < target { 0.5 * (min_h.saturating_sub(len) as f32 / min_h as f32) } else { off * off };
            let total = best[j] + size + if end { 0.0 } else { costs[at[i]] };
            if total < best[i] {
                best[i] = total;
                from[i] = j;
            }
        }
    }

    let mut out = Vec::new();
    let mut i = at.len() - 1;
    while i > 0 {
        let j = from[i];
        out.push(Slice {
            y: at[j] as u32,
            height: (at[i] - at[j]) as u32,
            blank: is_blank(&rows[at[j]..at[i]]),
        });
        i = j;
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    const PARAMS: Params = Params { target_ratio: 1.5, max_height: 4096 };

    /// White page with noisy "panels" at the given vertical ranges.
    fn page(w: u32, h: u32, panels: &[(u32, u32)]) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let ink = panels.iter().any(|&(a, b)| y >= a && y < b) && (x * 7 + y * 13) % 29 < 14;
            let v = if ink { 0 } else { 255 };
            Rgba([v, v, v, 255])
        })
    }

    fn assert_covers(slices: &[Slice], h: u32) {
        let mut y = 0;
        for s in slices {
            assert_eq!(s.y, y);
            y += s.height;
        }
        assert_eq!(y, h);
    }

    #[test]
    fn short_page_is_untouched() {
        let s = slice(&page(400, 700, &[(0, 700)]), PARAMS);
        assert_eq!(s, vec![Slice { y: 0, height: 700, blank: false }]);
    }

    #[test]
    fn cuts_land_in_gutters() {
        let panels = [(20, 480), (540, 1150), (1210, 1600), (1660, 2300), (2360, 2900)];
        let slices = slice(&page(400, 2920, &panels), PARAMS);
        assert_covers(&slices, 2920);
        assert!(slices.len() > 1);
        for s in &slices[1..] {
            assert!(!panels.iter().any(|&(a, b)| s.y > a && s.y < b), "cut through a panel at {}", s.y);
        }
    }

    #[test]
    fn page_without_gutter_stays_bounded() {
        let slices = slice(&page(400, 5000, &[(0, 5000)]), PARAMS);
        assert_covers(&slices, 5000);
        assert!(slices.iter().all(|s| s.height <= 870));
    }

    #[test]
    fn flags_blank_slices() {
        let slices = slice(&page(400, 3000, &[(0, 300), (2700, 3000)]), PARAMS);
        assert_covers(&slices, 3000);
        assert!(slices.iter().any(|s| s.blank));
        assert!(!slices[0].blank);
    }

    #[test]
    fn respects_the_texture_limit() {
        let slices = slice(&page(2000, 9000, &[]), Params { target_ratio: 3.0, max_height: 2048 });
        assert_covers(&slices, 9000);
        assert!(slices.iter().all(|s| s.height <= 2048));
    }
}
