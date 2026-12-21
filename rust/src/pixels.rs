//! Pixels: the images the reader looks at, as grids of grey values (h x w, 0 black to 255 white, or ink 0
//! to 255 where a function says so), and what it does with them, each step written out as Pillow 12.3 does it, so
//! that every build does it the same: the grey of a colour, the rounding of a reduction, the pixels a rectangle
//! covers.
use crate::maps::HashMap;
use std::sync::Mutex;

/// An image of grey values, row by row: h rows of w.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grey {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Grey {
    pub fn new(w: usize, h: usize) -> Grey {
        Grey { w, h, px: vec![0; w * h] }
    }
    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.px[y * self.w + x]
    }
    /// `img.min()`, `img.max()`: an empty image raises in numpy - here a panic.
    pub fn min(&self) -> u8 {
        *self.px.iter().min().expect("zero-size array to reduction operation minimum")
    }
    pub fn max(&self) -> u8 {
        *self.px.iter().max().expect("zero-size array to reduction operation maximum")
    }
}

/// A bitmap pdfium draws (BGRx, stride bytes to a row) in grey: each pixel (19595 R + 38470 G + 7471 B + 32768)
/// >> 16, ITU-R 601's weights in 16 bits.
pub fn grey_of(data: &[u8], w: usize, h: usize, stride: usize) -> Grey {
    let mut out = Grey::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let p = &data[y * stride + 4 * x..y * stride + 4 * x + 3];
            let (b, g, r) = (p[0] as u32, p[1] as u32, p[2] as u32);
            out.px[y * w + x] = ((r * 19595 + g * 38470 + b * 7471 + 0x8000) >> 16) as u8;
        }
    }
    out
}

/// What changes between two bitmaps pdfium draws (BGRx, stride bytes to a row), in grey: each colour channel's
/// change, in the weights of grey.
pub fn grey_change(data: &[u8], other: &[u8], w: usize, h: usize, stride: usize) -> Grey {
    let mut out = Grey::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let k = y * stride + 4 * x;
            let d = |c: usize| (data[k + c] as i32 - other[k + c] as i32).unsigned_abs();
            let (blue, green, red) = (d(0), d(1), d(2));
            out.px[y * w + x] = ((red * 19595 + green * 38470 + blue * 7471 + 0x8000) >> 16) as u8;
        }
    }
    out
}

type Weights = (Vec<usize>, Vec<usize>, Vec<i64>);

static BOX_WEIGHTS: Mutex<Option<HashMap<(usize, usize), std::sync::Arc<Weights>>>> = Mutex::new(None);

/// How n pixels are reduced (or stretched) to m by their average, as Pillow's box filter does it: for each of the
/// m, the run of the n it covers - those whose middle its box holds, an edge counted on its left side - and the
/// weight each of them has, 1 over their count, in 22 bits after the point: (firsts, ends, weights), each m long.
pub fn box_weights(n: usize, m: usize) -> std::sync::Arc<Weights> {
    let mut cache = BOX_WEIGHTS.lock().unwrap();
    let cache = cache.get_or_insert_with(HashMap::default);
    if let Some(w) = cache.get(&(n, m)) {
        return w.clone();
    }
    let scale = n as f64 / m as f64;
    let wide = if scale > 1.0 { scale } else { 1.0 };
    let support = 0.5 * wide;
    let inv = 1.0 / wide;
    let (mut firsts, mut ends, mut weights) = (vec![], vec![], vec![]);
    for i in 0..m {
        let centre = (i as f64 + 0.5) * scale;
        let lo = ((centre - support + 0.5) as i64).max(0);
        let hi = ((centre + support + 0.5) as i64).min(n as i64);
        let covered: Vec<i64> = (lo..hi).filter(|&x| {
            let v = (x as f64 - centre + 0.5) * inv;
            -0.5 < v && v <= 0.5
        }).collect();
        firsts.push(*covered.first().unwrap_or(&lo) as usize);
        ends.push(covered.last().map(|c| c + 1).unwrap_or(lo) as usize);
        weights.push(if covered.is_empty() { 0 } else { (0.5 + 1.0 / covered.len() as f64 * (1u64 << 22) as f64) as i64 });
    }
    let w = std::sync::Arc::new((firsts, ends, weights));
    cache.insert((n, m), w.clone());
    w
}

/// The image reduced (or stretched) to w x h, each pixel the average of the pixels it covers (box_weights): across
/// first, rounded to whole grey values, then down, rounded again (box_passes). A very tall image (over 100 times as
/// tall as wide) made lower is reduced down first, then across.
pub fn box_resize(img: &Grey, w: usize, h: usize) -> Grey {
    if img.h > img.w * 100 && h < img.h {
        return box_passes(&box_passes(img, img.w, h), w, h);
    }
    box_passes(img, w, h)
}

/// The image reduced (or stretched) to w x h: across, then down (box_resize). Each pixel is half a unit of the 22
/// bits plus its weight times the sum of the pixels it covers, cut to whole grey values.
pub fn box_passes(img: &Grey, w: usize, h: usize) -> Grey {
    let mut out = img.clone();
    if w != img.w {
        let k = box_weights(img.w, w);
        let (firsts, ends, weights) = (&k.0, &k.1, &k.2);
        let mut next = Grey::new(w, out.h);
        let mut sums = vec![0i64; out.w + 1];
        for y in 0..out.h {
            for x in 0..out.w {
                sums[x + 1] = sums[x] + out.px[y * out.w + x] as i64;
            }
            for i in 0..w {
                let v = ((sums[ends[i]] - sums[firsts[i]]) * weights[i] + (1 << 21)) >> 22;
                next.px[y * w + i] = v.clamp(0, 255) as u8;
            }
        }
        out = next;
    }
    if h != img.h {
        let k = box_weights(img.h, h);
        let (firsts, ends, weights) = (&k.0, &k.1, &k.2);
        let mut next = Grey::new(out.w, h);
        let mut sums = vec![0i64; out.h + 1];
        for x in 0..out.w {
            for y in 0..out.h {
                sums[y + 1] = sums[y] + out.px[y * out.w + x] as i64;
            }
            for j in 0..h {
                let v = ((sums[ends[j]] - sums[firsts[j]]) * weights[j] + (1 << 21)) >> 22;
                next.px[j * out.w + x] = v.clamp(0, 255) as u8;
            }
        }
        out = next;
    }
    out
}

/// Each pixel the largest of the size x size pixels around it, as far as the image goes.
pub fn max_filter(img: &Grey, size: usize) -> Grey {
    let m = (size - 1) / 2;
    let (w, h) = (img.w, img.h);
    let mut across = img.clone();
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (x.saturating_sub(m), (x + m).min(w.saturating_sub(1)));
            across.px[y * w + x] = (a..=b).map(|i| img.px[y * w + i]).max().unwrap();
        }
    }
    let mut out = across.clone();
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (y.saturating_sub(m), (y + m).min(h.saturating_sub(1)));
            out.px[y * w + x] = (a..=b).map(|j| across.px[j * w + x]).max().unwrap();
        }
    }
    out
}

/// The image with the pixels that have the grey of pixel (x, y) and reach it through such pixels side by side, not
/// corner to corner, set to value.
pub fn flood(img: &Grey, x: usize, y: usize, value: u8) -> Grey {
    let mut out = img.clone();
    let ground = out.at(x, y);
    if ground == value {
        return out;
    }
    let (w, h) = (img.w, img.h);
    let mut stack = vec![(x, y)];
    out.px[y * w + x] = value;
    while let Some((i, j)) = stack.pop() {
        let mut try_ = |a: usize, b: usize, out: &mut Grey| {
            if img.px[b * w + a] == ground && out.px[b * w + a] != value {
                out.px[b * w + a] = value;
                stack.push((a, b));
            }
        };
        if i > 0 {
            try_(i - 1, j, &mut out);
        }
        if i + 1 < w {
            try_(i + 1, j, &mut out);
        }
        if j > 0 {
            try_(i, j - 1, &mut out);
        }
        if j + 1 < h {
            try_(i, j + 1, &mut out);
        }
    }
    out
}

/// The image with a rectangle filled with value: its corners cut to whole pixels toward 0, both ends taken in.
/// Corners out of order raise ValueError - here a panic.
pub fn fill_box(img: &Grey, x0: f64, y0: f64, x1: f64, y1: f64, value: u8) -> Grey {
    if x1 < x0 || y1 < y0 {
        panic!("ValueError: a rectangle's corners are out of order");
    }
    let mut out = img.clone();
    let (w, h) = (out.w as i64, out.h as i64);
    let (x0, y0, x1, y1) = (x0 as i64, y0 as i64, x1 as i64, y1 as i64);
    if y0 >= h || y1 < 0 || x0 >= w || x1 < 0 {
        return out;
    }
    for y in y0.max(0)..=y1.min(h - 1) {
        for x in x0.max(0)..=x1.min(w - 1) {
            out.px[(y * w + x) as usize] = value;
        }
    }
    out
}

/// A w x h image of 0 with img in it, its corner at (dx, dy), as far as the image goes.
pub fn pasted(img: &Grey, w: usize, h: usize, dx: i64, dy: i64) -> Grey {
    let mut out = Grey::new(w, h);
    let (iw, ih) = (img.w as i64, img.h as i64);
    let (x0, y0, x1, y1) = (dx.max(0), dy.max(0), (dx + iw).min(w as i64), (dy + ih).min(h as i64));
    if x0 < x1 && y0 < y1 {
        for y in y0..y1 {
            for x in x0..x1 {
                out.px[(y as usize) * w + x as usize] = img.px[((y - dy) * iw + (x - dx)) as usize];
            }
        }
    }
    out
}

/// The pixels of the box x0, y0 to x1, y1 (the end not in it); 0 where the box goes past the image.
pub fn cropped(img: &Grey, x0: i64, y0: i64, x1: i64, y1: i64) -> Grey {
    pasted(img, (x1 - x0).max(0) as usize, (y1 - y0).max(0) as usize, -x0, -y0)
}

/// Ink where the image is over half of 255, 255, and else 0.
pub fn inked(img: &Grey) -> Grey {
    Grey { w: img.w, h: img.h, px: img.px.iter().map(|&v| if v > 127 { 255 } else { 0 }).collect() }
}

/// The box (x0, y0, x1, y1, the end not in it) of the pixels that are not 0, or None.
pub fn ink_box(img: &Grey) -> Option<(i64, i64, i64, i64)> {
    let rows: Vec<usize> = (0..img.h).filter(|&y| (0..img.w).any(|x| img.at(x, y) != 0)).collect();
    let cols: Vec<usize> = (0..img.w).filter(|&x| (0..img.h).any(|y| img.at(x, y) != 0)).collect();
    if rows.is_empty() {
        return None;
    }
    Some((cols[0] as i64, rows[0] as i64, *cols.last().unwrap() as i64 + 1, *rows.last().unwrap() as i64 + 1))
}

pub fn pixel_sum(img: &Grey) -> i64 {
    img.px.iter().map(|&v| v as i64).sum()
}

/// The product of two, on 255.
pub fn multiplied(a: &Grey, b: &Grey) -> Grey {
    Grey { w: a.w, h: a.h, px: a.px.iter().zip(&b.px).map(|(&x, &y)| (x as u32 * y as u32 / 255) as u8).collect() }
}

/// a less b, at least 0.
pub fn subtracted(a: &Grey, b: &Grey) -> Grey {
    Grey { w: a.w, h: a.h, px: a.px.iter().zip(&b.px).map(|(&x, &y)| x.saturating_sub(y)).collect() }
}

pub fn grey_counts(img: &Grey) -> [i64; 256] {
    let mut out = [0i64; 256];
    for &v in &img.px {
        out[v as usize] += 1;
    }
    out
}
