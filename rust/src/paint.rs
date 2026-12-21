//! Drawn things as they paint the page: the matrices of forms, an object's box on the page, a filled area
//! (Area), clipping paths (clips_of), and what paints where (Paint).
use crate::pdfium::{PageObject, R};
use crate::py;
use std::cell::RefCell;
use std::rc::Rc;

pub type Pt = (f64, f64);
pub type Box4 = (f64, f64, f64, f64);

/// The matrices of the forms (form XObjects) the object lies in, innermost first.
pub fn form_matrices(obj: &PageObject) -> Vec<R::FS_MATRIX> {
    let mut out = vec![];
    let mut form = obj.container.clone();
    while let Some(f) = form {
        let mut m = R::FS_MATRIX::default();
        unsafe { R::FPDFPageObj_GetMatrix(f.raw, &mut m) };
        out.push(m);
        form = f.container.clone();
    }
    out
}

pub fn on_page(pts: Vec<Pt>, mats: &[R::FS_MATRIX]) -> Vec<Pt> {
    let mut pts = pts;
    for m in mats {
        let (a, b, c, d, e, f) = (m.a as f64, m.b as f64, m.c as f64, m.d as f64, m.e as f64, m.f as f64);
        pts = pts.iter().map(|&(x, y)| (a * x + c * y + e, b * x + d * y + f)).collect();
    }
    pts
}

pub fn box_on_page(obj: &PageObject) -> Box4 {
    let (mut l, mut b, mut r, mut t) = (0f32, 0f32, 0f32, 0f32);
    unsafe { R::FPDFPageObj_GetBounds(obj.raw, &mut l, &mut b, &mut r, &mut t) };
    let (l, b, r, t) = (l as f64, b as f64, r as f64, t as f64);
    let pts = on_page(vec![(l, b), (l, t), (r, b), (r, t)], &form_matrices(obj));
    (py::min_of(pts.iter().map(|p| p.0)), py::min_of(pts.iter().map(|p| p.1)),
     py::max_of(pts.iter().map(|p| p.0)), py::max_of(pts.iter().map(|p| p.1)))
}

pub fn in_box(k: Box4, p: Pt) -> bool {
    k.0 <= p.0 && p.0 <= k.2 && k.1 <= p.1 && p.1 <= k.3
}

/// A filled area: its subpaths as closed polygons on the page, and its fill rule (1 even-odd, else nonzero). A frame
/// drawn as one path with a hole in the middle paints only the ring (the table frames do not cover »Samlet:«). The
/// control points of a curve stand for the curve.
pub struct Area {
    pub fill_rule: i32,
    pub polys: Vec<Vec<Pt>>,
}

impl Area {
    pub fn new(count: i32, segment: impl Fn(i32) -> R::FPDF_PATHSEGMENT, mats: &[R::FS_MATRIX], fill_rule: i32) -> Area {
        let mut polys = vec![];
        let mut cur: Vec<Pt> = vec![];
        for i in 0..count.max(0) {
            let sg = segment(i);
            let (mut x, mut y) = (0f32, 0f32);
            unsafe { R::FPDFPathSegment_GetPoint(sg, &mut x, &mut y) };
            if unsafe { R::FPDFPathSegment_GetType(sg) } == R::FPDF_SEGMENT_MOVETO && !cur.is_empty() {
                polys.push(std::mem::take(&mut cur));
            }
            cur.push((x as f64, y as f64));
        }
        if !cur.is_empty() {
            polys.push(cur);
        }
        let polys = polys.into_iter().filter(|p| p.len() >= 3).map(|p| on_page(p, mats)).collect();
        Area { fill_rule, polys }
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        let (mut winding, mut crossings) = (0i64, 0i64);
        for poly in &self.polys {
            for i in 0..poly.len() {
                let (x1, y1) = poly[if i == 0 { poly.len() - 1 } else { i - 1 }];
                let (x2, y2) = poly[i];
                if (y1 > y) != (y2 > y) && x < (x2 - x1) * (y - y1) / (y2 - y1) + x1 {
                    crossings += 1;
                    winding += if y2 > y1 { 1 } else { -1 };
                }
            }
        }
        if self.fill_rule == 1 { crossings % 2 == 1 } else { winding != 0 }
    }
}

/// The object's clipping paths and those of the forms it lies in: a point shows only inside all of them.
pub fn clips_of(obj: &Rc<PageObject>) -> Vec<Area> {
    let mut out = vec![];
    let mut o = Some(obj.clone());
    while let Some(ob) = o {
        let clip = unsafe { R::FPDFPageObj_GetClipPath(ob.raw) };
        if !clip.is_null() {
            let mats = form_matrices(&ob);
            for i in 0..unsafe { R::FPDFClipPath_CountPaths(clip) }.max(0) {
                let f = Area::new(unsafe { R::FPDFClipPath_CountPathSegments(clip, i) },
                                  |j| unsafe { R::FPDFClipPath_GetPathSegment(clip, i, j) }, &mats, 2);
                if !f.polys.is_empty() {
                    out.push(f);
                }
            }
        }
        o = ob.container.clone();
    }
    out
}

pub type Colour4 = (u32, u32, u32, u32);

/// An object's colour as the getter gives it - (r, g, b, alpha) - or None where pdfium has none.
pub fn colour_of(raw: R::FPDF_PAGEOBJECT, getter: unsafe extern "C" fn(R::FPDF_PAGEOBJECT, *mut u32, *mut u32, *mut u32, *mut u32) -> R::FPDF_BOOL) -> Option<Colour4> {
    let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
    if unsafe { getter(raw, &mut r, &mut g, &mut b, &mut a) } != 0 { Some((r, g, b, a)) } else { None }
}

/// An image's alpha channel as it is drawn: (bytes, width, height, stride).
pub type Alpha = (Vec<u8>, usize, usize, usize);

/// Something that paints on the page - a filled path, an image, a shading - with its place in the stream (i), and what
/// it paints. It is opaque only without transparency of its own, in no form drawn at less than full opacity - a form's
/// alpha is all of its content's: the light blue boxes drawn over »x 100« and »Assets = Equity + Liabilities« - and,
/// for a path, with alpha 255 in the fill. A form that is only a transparency group is opaque: the front card over the
/// cards behind it, each in a group of its own; pdfium does not tell a group from a blend mode in a form. An image with
/// an alpha channel (SMask) paints only where it is opaque: icons often have a transparent background. And only what is
/// opaque is a known background (hidden_glyphs): a grey ellipse at less than full opacity under »Amérique latine« does
/// not make the grey text the background's colour.
pub struct Paint {
    pub i: usize,
    pub obj: Rc<PageObject>,
    doc: R::FPDF_DOCUMENT,
    page: R::FPDF_PAGE,
    pub box_: Box4,
    pub clip: Vec<Area>,
    pub image: bool,
    pub area: Option<Area>,
    pub colour: Option<(u32, u32, u32)>,
    alpha: RefCell<Option<Option<Alpha>>>,
    pub opaque: bool,
    pub visible: bool,
}

impl Paint {
    pub fn new(i: usize, obj: &Rc<PageObject>, doc: R::FPDF_DOCUMENT, page: R::FPDF_PAGE) -> Paint {
        let box_ = box_on_page(obj);
        let clip = clips_of(obj);
        let image = obj.kind == R::FPDF_PAGEOBJ_IMAGE;
        let mut opaque = unsafe { R::FPDFPageObj_HasTransparency(obj.raw) } == 0;
        let mut o = obj.container.clone();
        while let Some(ob) = o {
            if !opaque {
                break;
            }
            let c = colour_of(ob.raw, R::FPDFPageObj_GetFillColor);
            opaque = c.is_none_or(|c| c.3 == 255);
            o = ob.container.clone();
        }
        let (mut area, mut colour, visible);
        if obj.kind == R::FPDF_PAGEOBJ_PATH {
            let (mut fm, mut st) = (0i32, 0i32);
            unsafe { R::FPDFPath_GetDrawMode(obj.raw, &mut fm, &mut st) };
            let mut own = R::FS_MATRIX::default();
            unsafe { R::FPDFPageObj_GetMatrix(obj.raw, &mut own) };
            let mut mats = vec![own];
            mats.extend(form_matrices(obj));
            let raw = obj.raw;
            area = Some(Area::new(unsafe { R::FPDFPath_CountSegments(raw) }, |j| unsafe { R::FPDFPath_GetPathSegment(raw, j) }, &mats, fm));
            let c = colour_of(obj.raw, R::FPDFPageObj_GetFillColor);
            colour = c.map(|c| (c.0, c.1, c.2));
            opaque = opaque && c.is_some_and(|c| c.3 == 255);
            visible = c.is_none_or(|c| c.3 > 0);
        } else {
            area = None;
            colour = None;
            visible = true;
        }
        let _ = (&mut area, &mut colour);
        Paint { i, obj: obj.clone(), doc, page, box_, clip, image, area, colour, alpha: RefCell::new(None), opaque, visible }
    }

    /// The image's alpha channel as it is drawn (None: no alpha channel). Read only when asked for.
    pub fn alpha(&self) -> std::cell::Ref<'_, Option<Alpha>> {
        if self.alpha.borrow().is_none() {
            let mut got = None;
            unsafe {
                let bm = R::FPDFImageObj_GetRenderedBitmap(self.doc, self.page, self.obj.raw);
                if !bm.is_null() {
                    if R::FPDFBitmap_GetFormat(bm) == R::FPDFBitmap_BGRA {
                        let (w, h, st) = (R::FPDFBitmap_GetWidth(bm) as usize, R::FPDFBitmap_GetHeight(bm) as usize, R::FPDFBitmap_GetStride(bm) as usize);
                        let buf = std::slice::from_raw_parts(R::FPDFBitmap_GetBuffer(bm) as *const u8, st * h).to_vec();
                        got = Some((buf, w, h, st));
                    }
                    R::FPDFBitmap_Destroy(bm);
                }
            }
            *self.alpha.borrow_mut() = Some(got);
        }
        std::cell::Ref::map(self.alpha.borrow(), |a| a.as_ref().unwrap())
    }

    /// Whether it paints the point p - fully: opaquely; otherwise: at all.
    pub fn paints(&self, p: Pt, fully: bool) -> bool {
        if !in_box(self.box_, p) || !self.visible {
            return false;
        }
        if let Some(area) = &self.area {
            if !area.contains(p.0, p.1) {
                return false;
            }
        }
        if !self.clip.iter().all(|c| c.contains(p.0, p.1)) {
            return false;
        }
        if self.image {
            if let Some((data, w, h, st)) = &*self.alpha() {
                let (l, b, r, t) = self.box_;
                let px = ((w - 1) as i64).min(0.max(((p.0 - l) / py::max(r - l, 1e-6) * *w as f64) as i64)) as usize;
                let py_ = ((h - 1) as i64).min(0.max(((t - p.1) / py::max(t - b, 1e-6) * *h as f64) as i64)) as usize;
                let a = data[py_ * st + 4 * px + 3];
                return if fully { a == 255 } else { a > 0 };
            }
        }
        true
    }
}
