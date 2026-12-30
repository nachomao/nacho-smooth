//! Liquid Glass as a thick piece of glass: its rim is round, bends what is behind it by Snell's law, a little more for
//! blue than for red, and mirrors what is beside it the more the steeper it gets.
use nacho_smooth_shapes::color::Color;
use nacho_smooth_shapes::Rect;
use std::sync::Arc;

/// Unblurred BGRA pixels covering a full monitor (`0..screen_w, 0..screen_h`).
#[derive(Clone)]
pub struct SharpImage {
    pub w: u32,
    pub h: u32,
    pub bgra: Arc<Vec<u8>>,
}

/// Unblurred BGRA pixels covering a sub-rectangle of a monitor.
struct SharpCrop<'a> {
    /// Origin `(x, y)` of this crop in physical monitor pixels.
    ox: i32,
    oy: i32,
    w: u32,
    h: u32,
    /// Scale from physical monitor pixels to crop pixels (`1.0` for native capture).
    sx: f32,
    sy: f32,
    bgra: &'a [u8],
}

/// Parameters describing one Liquid Glass surface in physical overlay pixels.
#[derive(Clone, Copy, Debug)]
pub struct LiquidParams {
    pub rect: Rect,
    pub radius: f32,
    pub scale: f32,
    pub dark: bool,
    pub accent: Color,
    /// `0.0` (ultra-clear crystal) to `1.0` (dense, high legibility).
    pub tint_t: f32,
    /// `0.0` (razor-sharp crystal) to `1.0` (clean light frost).
    pub blur: f32,
    /// `0.0` (border off) to `1.0` (border clearer); amplifies outer-lip specular glint.
    pub border_boost: f32,
}

pub const MAX_STATIC_PIXELS: f32 = 1_200_000.0;

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
fn sd_rounded_rect(px: f32, py: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = px.abs() - hx + r;
    let qy = py.abs() - hy + r;
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn sample_bilinear(src: &[u8], w: usize, h: usize, x: f32, y: f32) -> [f32; 3] {
    let cx = x.clamp(0.0, (w - 1) as f32);
    let cy = y.clamp(0.0, (h - 1) as f32);
    let x0 = cx.floor() as usize;
    let y0 = cy.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = cx - x0 as f32;
    let fy = cy - y0 as f32;
    let ifx = 1.0 - fx;
    let ify = 1.0 - fy;
    let i00 = (y0 * w + x0) * 4;
    let i10 = (y0 * w + x1) * 4;
    let i01 = (y1 * w + x0) * 4;
    let i11 = (y1 * w + x1) * 4;
    let w00 = ifx * ify;
    let w10 = fx * ify;
    let w01 = ifx * fy;
    let w11 = fx * fy;
    [
        src[i00] as f32 * w00 + src[i10] as f32 * w10 + src[i01] as f32 * w01 + src[i11] as f32 * w11,
        src[i00 + 1] as f32 * w00 + src[i10 + 1] as f32 * w10 + src[i01 + 1] as f32 * w01 + src[i11 + 1] as f32 * w11,
        src[i00 + 2] as f32 * w00 + src[i10 + 2] as f32 * w10 + src[i01 + 2] as f32 * w01 + src[i11 + 2] as f32 * w11,
    ]
}

#[inline]
fn sample_channel(src: &[u8], w: usize, h: usize, x: f32, y: f32, ch: usize) -> f32 {
    let cx = x.clamp(0.0, (w - 1) as f32);
    let cy = y.clamp(0.0, (h - 1) as f32);
    let x0 = cx.floor() as usize;
    let y0 = cy.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = cx - x0 as f32;
    let fy = cy - y0 as f32;
    let i00 = (y0 * w + x0) * 4 + ch;
    let i10 = (y0 * w + x1) * 4 + ch;
    let i01 = (y1 * w + x0) * 4 + ch;
    let i11 = (y1 * w + x1) * 4 + ch;
    let top = src[i00] as f32 + (src[i10] as f32 - src[i00] as f32) * fx;
    let bot = src[i01] as f32 + (src[i11] as f32 - src[i01] as f32) * fx;
    top + (bot - top) * fy
}

fn frost(blur: f32, scale: f32) -> usize {
    let blur = blur.clamp(0.0, 1.0);
    if blur < 0.02 {
        0
    } else {
        (blur * 5.5 * scale).round().max(1.0) as usize
    }
}
/// How many pixels around the glass can be seen in it: the rim mirrors what is beside it, and all of that is blurred.
pub(crate) fn reach(blur: f32, scale: f32) -> i32 {
    (54.0 * scale).ceil() as i32 + 2 * frost(blur, scale) as i32 + 8
}

/// Everything about one piece of glass that is the same for all its pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Optics {
    pub radius: f32,
    /// How wide the round rim is.
    pub bezel: f32,
    /// Radius of the corners the rim slopes to. They are rounder than the outer ones, so that two sides meet without a crease.
    pub inner: f32,
    /// Radius of the box blur, which is done twice.
    pub frost: usize,
    /// How far around the glass its picture reaches.
    pub pad: usize,
    pub zoom: f32,
    pub lip_inv: f32,
    pub lip: f32,
    /// Radius of the blur of what is mirrored, in a picture a quarter as large.
    pub haze: usize,
    pub tint: [f32; 3],
    pub tint_a: f32,
    pub sat: f32,
    pub gain: f32,
    pub bias: f32,
}

impl Optics {
    /// How much light slows down in it: blue, green and red.
    const SLOWS: [f32; 3] = [1.56, 1.51, 1.46];

    /// For glass drawn with `w`×`h` pixels, each of which is `1 / ds` of those on the screen.
    pub fn new(p: &LiquidParams, (w, h): (f32, f32), ds: f32) -> Optics {
        let s = (p.scale * ds).max(0.25);
        // What is low is mostly rim, and what lies on it has to stay easy to read. In between there is no jump, as one grows
        // into the other.
        let high = h / s;
        let t = ((high - 80.0) / 120.0).clamp(0.0, 1.0);
        let bezel = (h * lerp(0.24, 0.40, t * t * (3.0 - 2.0 * t))).clamp(9.0 * s, 38.0 * s);
        let radius = (p.radius * ds).clamp(0.0, w.min(h) / 2.0);
        let frost = frost(p.blur, s);
        let t = p.tint_t.clamp(0.0, 1.0);
        let boost = 1.0 + 0.35 * p.border_boost.clamp(0.0, 1.0);
        let (hue, _, _) = p.accent.hsl();
        let (tint, tint_a, sat, lip, gain, bias) = if p.dark {
            (Color::from_hsl(hue, 0.10, 0.08), lerp(0.05, 0.48, t), 1.30, 0.48 * boost, lerp(1.02, 0.72, t), lerp(0.0, 0.02, t))
        } else {
            (Color::from_hsl(hue, 0.06, 0.99), lerp(0.03, 0.44, t), 1.18, 0.825 * boost, lerp(1.01, 0.80, t), (1.0 - lerp(1.0, 0.80, t)) * 0.65)
        };
        Optics {
            radius,
            bezel,
            inner: radius.max(bezel * 1.25).min(w.min(h) / 2.0),
            frost,
            pad: reach(p.blur, s) as usize,
            zoom: 0.015 * ((160.0 - high) / 60.0).clamp(0.0, 1.0),
            lip_inv: 1.0 / (1.1 * s),
            lip,
            haze: (1.75 * s).round().max(1.0) as usize,
            tint: [tint.r, tint.g, tint.b],
            tint_a,
            sat,
            gain,
            bias,
        }
    }
}

/// Fill the rows of a picture, on several processors if it is large. `f` gets the first row and the bytes from there on.
fn rows(out: &mut [u8], line: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    const WORTH: usize = 64 * 1024;
    let n = out.len() / line.max(1);
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(out.len() / 4 / WORTH + 1);
    let each = n.div_ceil(hands).max(1);
    std::thread::scope(|s| {
        let mut parts = out.chunks_mut(each * line).enumerate();
        let first = parts.next();
        for (i, part) in parts {
            let f = &f;
            s.spawn(move || f(i * each, part));
        }
        if let Some((_, part)) = first {
            f(0, part);
        }
    });
}

/// Fast 2-iteration separable box blur over a small BGRA crop (smooth near-Gaussian).
fn blur_crop(bgra: &mut [u8], w: usize, h: usize, radius: usize) {
    if w == 0 || h == 0 || radius == 0 {
        return;
    }
    let r = radius.min(w.max(h));
    let (div, line) = ((2 * r + 1) as u32, w * 4);
    let mut tmp = vec![0u8; bgra.len()];
    for _ in 0..2 {
        let src = &bgra[..];
        rows(&mut tmp, line, |y0, out| {
            for (row, dst) in src[y0 * line..].chunks_exact(line).zip(out.chunks_exact_mut(line)) {
                let at = |i: usize| &row[i.min(w - 1) * 4..][..3];
                let mut sum = [0u32; 3];
                for k in 0..=2 * r {
                    at(k.saturating_sub(r)).iter().zip(&mut sum).for_each(|(v, s)| *s += *v as u32);
                }
                for (i, px) in dst.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    *px = [(sum[0] / div) as u8, (sum[1] / div) as u8, (sum[2] / div) as u8, 255];
                    let (add, sub) = (at(i + r + 1), at(i.saturating_sub(r)));
                    (0..3).for_each(|c| sum[c] = sum[c] + add[c] as u32 - sub[c] as u32);
                }
            }
        });
        let src = &tmp[..];
        rows(bgra, line, |y0, out| {
            // All columns at once, so that memory is read in the order it is in.
            let at = |i: usize| &src[i.min(h - 1) * line..][..line];
            let mut sum = vec![0u32; line];
            for k in y0..=y0 + 2 * r {
                at(k.saturating_sub(r)).iter().zip(&mut sum).for_each(|(v, s)| *s += *v as u32);
            }
            for (i, dst) in out.chunks_exact_mut(line).enumerate() {
                let y = y0 + i;
                let (add, sub) = (at(y + r + 1), at(y.saturating_sub(r)));
                for (((d, s), a), b) in dst.iter_mut().zip(&mut sum).zip(add).zip(sub) {
                    *d = (*s / div) as u8;
                    *s = *s + *a as u32 - *b as u32;
                }
            }
        });
    }
}

/// The same picture with a quarter of the pixels each way, blurred.
fn shrink(px: &[u8], w: usize, h: usize, haze: usize) -> (Vec<u8>, usize, usize) {
    let (sw, sh) = (w.div_ceil(4), h.div_ceil(4));
    let mut out = vec![255u8; sw * sh * 4];
    rows(&mut out, sw * 4, |y0, out| {
        for (i, to) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i % sw * 4, (y0 + i / sw) * 4);
            for (c, to) in to.iter_mut().take(3).enumerate() {
                let sum: u32 = (0..16).map(|k| px[((y + k / 4).min(h - 1) * w + (x + k % 4).min(w - 1)) * 4 + c] as u32).sum();
                *to = ((sum + 8) / 16) as u8;
            }
        }
    });
    blur_crop(&mut out, sw, sh, haze);
    (out, sw, sh)
}

/// The glass over a small picture at full size, to compare the graphics card with.
#[cfg(test)]
pub(crate) fn reference(w: u32, h: u32, bgra: &[u8], params: LiquidParams) -> Vec<u8> {
    refract_crop(&SharpCrop { ox: 0, oy: 0, w, h, sx: 1.0, sy: 1.0, bgra }, params, f32::MAX).2
}

/// Convenience wrapper for refracting against a full-monitor `SharpImage`.
pub fn refract_image(img: &SharpImage, screen: (f32, f32), params: LiquidParams) -> (u32, u32, Vec<u8>) {
    refract_within(img, screen, params, MAX_STATIC_PIXELS)
}
/// The same with no more pixels than that, for glass that has to be there at once.
pub fn refract_within(img: &SharpImage, screen: (f32, f32), params: LiquidParams, max_pixels: f32) -> (u32, u32, Vec<u8>) {
    let crop = SharpCrop { ox: 0, oy: 0, w: img.w, h: img.h, sx: img.w as f32 / screen.0.max(1.0), sy: img.h as f32 / screen.1.max(1.0), bgra: &img.bgra };
    refract_crop(&crop, params, max_pixels)
}

/// Renders opaque premultiplied BGRA pixels for a single Liquid Glass rounded rectangle
/// from a sharp source crop. Returns `(width, height, bgra)`. `prism` does the same on the graphics card.
fn refract_crop(crop: &SharpCrop, params: LiquidParams, max_pixels: f32) -> (u32, u32, Vec<u8>) {
    let raw_w = params.rect.w.round().max(1.0);
    let raw_h = params.rect.h.round().max(1.0);
    if crop.w == 0 || crop.h == 0 || crop.bgra.len() < (crop.w as usize * crop.h as usize * 4) {
        return (raw_w as u32, raw_h as u32, vec![0; (raw_w as usize) * (raw_h as usize) * 4]);
    }
    let ds = (max_pixels / (raw_w * raw_h)).sqrt().min(1.0);
    let pw = (raw_w * ds).round().max(1.0) as usize;
    let ph = (raw_h * ds).round().max(1.0) as usize;
    let (ds_x, ds_y) = (pw as f32 / raw_w, ph as f32 / raw_h);
    let (hx, hy) = (pw as f32 * 0.5, ph as f32 * 0.5);
    let o = Optics::new(&params, (pw as f32, ph as f32), ds_x.min(ds_y));
    let s = (params.scale * ds_x.min(ds_y)).max(0.25);
    let (radius, pad, pad_f) = (o.radius, o.pad, o.pad as f32);

    let cw = pw + pad * 2;
    let ch = ph + pad * 2;
    let (src_w, src_h) = (crop.w as usize, crop.h as usize);
    let mut patch = vec![255u8; cw * ch * 4];
    rows(&mut patch, cw * 4, |y0, out| {
        for (i, row) in out.chunks_exact_mut(cw * 4).enumerate() {
            let mon_y = params.rect.y + ((y0 + i) as f32 + 0.5 - pad_f) / ds_y;
            let sy = (mon_y - crop.oy as f32) * crop.sy - 0.5;
            for (px, to) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let mon_x = params.rect.x + (px as f32 + 0.5 - pad_f) / ds_x;
                let sx = (mon_x - crop.ox as f32) * crop.sx - 0.5;
                let bgr = sample_bilinear(crop.bgra, src_w, src_h, sx, sy);
                (0..3).for_each(|c| to[c] = (bgr[c] + 0.5) as u8);
            }
        }
    });
    if o.frost > 0 {
        blur_crop(&mut patch, cw, ch, o.frost);
    }

    let (around, aw, ah) = shrink(&patch, cw, ch, o.haze);

    // Saturation, gentle luminosity compression, and the airy tint over it.
    let (bias, inv_tint) = (o.bias * 255.0, 1.0 - o.tint_a);
    let [tr, tg, tb] = o.tint.map(|v| v * 255.0 * o.tint_a);
    let finish = |[b, g, r]: [f32; 3]| -> [f32; 3] {
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let one = |v: f32, tint: f32| ((luma + (v - luma) * o.sat) * o.gain + bias).clamp(0.0, 255.0) * inv_tint + tint;
        [one(b, tb), one(g, tg), one(r, tr)]
    };
    let write = |c: [f32; 3]| [(c[0] + 0.5) as u8, (c[1] + 0.5) as u8, (c[2] + 0.5) as u8, 255];
    // Farther in than this from every side, no pixel is bent, wherever the corners are.
    let flat = o.bezel.max(radius) + 1.0;
    const EPS: f32 = 0.75;

    let mut out = vec![0u8; pw * ph * 4];
    rows(&mut out, pw * 4, |y0, out| {
        for (i, row) in out.chunks_exact_mut(pw * 4).enumerate() {
            let y = y0 + i;
            let py = y as f32 + 0.5 - hy;
            let by = y as f32 + pad_f - py * o.zoom;
            let inner = py.abs() < hy - flat;
            for (x, to) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let px = x as f32 + 0.5 - hx;
                let bx = x as f32 + pad_f - px * o.zoom;
                let plain = || {
                    if o.zoom == 0.0 {
                        let at = ((y + pad) * cw + x + pad) * 4;
                        [patch[at] as f32, patch[at + 1] as f32, patch[at + 2] as f32]
                    } else {
                        sample_bilinear(&patch, cw, ch, bx, by)
                    }
                };
                if inner && px.abs() < hx - flat {
                    *to = write(finish(plain()));
                    continue;
                }
                let depth = (-sd_rounded_rect(px, py, hx, hy, radius)).max(0.0);
                if depth >= o.bezel {
                    *to = write(finish(plain()));
                    continue;
                }
                let gx = sd_rounded_rect(px + EPS, py, hx, hy, o.inner) - sd_rounded_rect(px - EPS, py, hx, hy, o.inner);
                let gy = sd_rounded_rect(px, py + EPS, hx, hy, o.inner) - sd_rounded_rect(px, py - EPS, hx, hy, o.inner);
                let glen = (gx * gx + gy * gy).sqrt();
                let (nx, ny) = if glen > 1e-5 { (gx / glen, gy / glen) } else { (0.0, -1.0) };
                // A squircle from the side: steep at the edge, flat where the rim ends.
                let om = 1.0 - depth.max(0.35) / o.bezel;
                let q = 1.0 - om.powi(4);
                let (rise, slope) = (q.sqrt().sqrt(), om.powi(3) / q.powf(0.75) * 1.7);
                let cos = 1.0 / (1.0 + slope * slope).sqrt();
                let sin = slope * cos;
                let thick = (rise * 1.7 + 1.0) * o.bezel;
                // The tangent of the angle between the way into the glass and the way through it.
                let bent = |c: usize| {
                    let sin2 = sin / Optics::SLOWS[c];
                    let cos2 = (1.0 - sin2 * sin2).sqrt();
                    let m = (sin * cos2 - cos * sin2) / (cos * cos2 + sin * sin2) * thick;
                    sample_channel(&patch, cw, ch, bx - nx * m, by - ny * m, c)
                };
                let through = finish([bent(0), bent(1), bent(2)]);
                let mirror = (1.0 - cos).powf(1.6) * 0.9 * (1.0 - depth / o.bezel);
                let far = (8.0 + 30.0 * cos) * s + depth;
                let beside = sample_bilinear(&around, aw, ah, (bx + nx * far + 0.5) / 4.0 - 0.5, (by + ny * far + 0.5) / 4.0 - 0.5);
                // The light comes from the top left, and leaves at the bottom right.
                let light = nx * -0.55 + ny * -0.835;
                let (lit, left) = (light.max(0.0), (-light).max(0.0));
                let glint = ((lit.powi(3) * 1.1 + left.powi(3) * 0.65 + 0.06) * (-depth * o.lip_inv).exp() + om * om * lit * lit * 0.1) * o.lip * 255.0;
                *to = write(std::array::from_fn(|c| through[c] * (1.0 - mirror) + beside[c] * 1.12 * mirror + glint));
            }
        }
    });
    (pw as u32, ph as u32, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nacho_smooth_shapes::color::rgb;
    use nacho_smooth_shapes::rect;

    fn stripes(w: u32, h: u32, period: u32) -> SharpImage {
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for _y in 0..h {
            for x in 0..w {
                let v = if (x / period) % 2 == 0 { 255u8 } else { 0u8 };
                bgra.extend_from_slice(&[v, v, v, 255]);
            }
        }
        SharpImage { w, h, bgra: Arc::new(bgra) }
    }

    #[test]
    fn bezel_refracts_and_disperses_while_center_stays_neutral_and_sharp() {
        let img = stripes(400, 120, 10);
        let p = LiquidParams { rect: rect(40.0, 30.0, 320.0, 60.0), radius: 22.0, scale: 1.0, dark: false, accent: rgb(0x7aa2f7), tint_t: 0.0, blur: 0.0, border_boost: 0.0 };
        let (w, h, out) = refract_image(&img, (400.0, 120.0), p);
        assert_eq!((w, h), (320, 60));

        // Flat center stays neutral (no RGB dispersion) on monochrome stripes.
        let mut center_min = 255u8;
        let mut center_max = 0u8;
        for x in 80..240 {
            let o = (30 * w as usize + x) * 4;
            let (b, g, r) = (out[o], out[o + 1], out[o + 2]);
            assert!((r as i16 - b as i16).abs() <= 2 && (r as i16 - g as i16).abs() <= 2, "center should be neutral at x={x}: {r},{g},{b}");
            center_min = center_min.min(g);
            center_max = center_max.max(g);
        }
        assert!(center_max - center_min > 200, "blur=0 keeps razor-sharp center stripes");

        // Curved left/right bezel separates RGB across stripe edges.
        let mut max_disp = 0i16;
        for y in 0..h as usize {
            for x in 0..16 {
                let o = (y * w as usize + x) * 4;
                max_disp = max_disp.max((out[o + 2] as i16 - out[o] as i16).abs());
            }
        }
        assert!(max_disp > 10, "expected chromatic dispersion on curved bezel, got {max_disp}");

        // Blur=1 softens center stripes noticeably.
        let (_, _, blurred) = refract_image(&img, (400.0, 120.0), LiquidParams { blur: 1.0, ..p });
        let (mut bmin, mut bmax) = (255u8, 0u8);
        for x in 80..240 {
            let g = blurred[(30 * w as usize + x) * 4 + 1];
            bmin = bmin.min(g);
            bmax = bmax.max(g);
        }
        assert!(bmax - bmin < center_max - center_min, "blur=1 should soften stripes");
    }

    #[test]
    fn handles_tiny_wide_and_square_corner_shapes() {
        let img = stripes(300, 100, 8);
        for (r, rad) in [(rect(0.0, 0.0, 1.0, 1.0), 0.0), (rect(10.0, 10.0, 10.0, 10.0), 0.0), (rect(0.0, 20.0, 2560.0, 60.0), 18.0)] {
            let (w, h, out) = refract_image(&img, (2560.0, 100.0), LiquidParams { rect: r, radius: rad, scale: 1.0, dark: true, accent: rgb(0x7aa2f7), tint_t: 0.4, blur: 0.5, border_boost: 0.5 });
            assert_eq!(out.len(), w as usize * h as usize * 4);
        }
    }

    #[test]
    fn downsampled_large_rect_preserves_exact_spatial_alignment() {
        // Place a bright marker block near the right/bottom interior (75%..85% X, 75%..85% Y)
        // of a 1200x900 rect inside a 1400x1100 image.
        let (sw, sh) = (1400u32, 1100u32);
        let mut bgra = vec![0u8; (sw * sh * 4) as usize];
        for y in 0..sh {
            for x in 0..sw {
                let o = ((y * sw + x) * 4) as usize;
                let hit = (1000..1120).contains(&x) && (755..845).contains(&y);
                let v = if hit { 255u8 } else { 20u8 };
                bgra[o] = v;
                bgra[o + 1] = v;
                bgra[o + 2] = v;
                bgra[o + 3] = 255;
            }
        }
        let crop = SharpCrop { ox: 0, oy: 0, w: sw, h: sh, sx: 1.0, sy: 1.0, bgra: &bgra };
        let params = LiquidParams { rect: rect(100.0, 80.0, 1200.0, 900.0), radius: 24.0, scale: 1.5, dark: false, accent: rgb(0x7aa2f7), tint_t: 0.0, blur: 0.0, border_boost: 0.0 };
        let (w, h, out) = refract_crop(&crop, params, 320_000.0);
        assert!((w * h) as f32 <= 320_000.0 * 1.05);
        // Expected marker center: (1060 - 100)/1200 = 0.80, (800 - 80)/900 = 0.80.
        let mx = (w as f32 * 0.80).round() as usize;
        let my = (h as f32 * 0.80).round() as usize;
        let hit_g = out[(my * w as usize + mx) * 4 + 1];
        let miss_g = out[((h as usize / 2) * w as usize + (w as usize / 2)) * 4 + 1];
        assert!(hit_g > 200, "marker should land at (0.8, 0.8) of downsampled output, got {hit_g}");
        assert!(miss_g < 60, "center should stay dark, got {miss_g}");
    }

    #[test]
    fn nothing_beyond_its_reach_can_be_seen_in_it() {
        let (w, h) = (580u32, 480u32);
        for (blur, scale) in [(0.0, 1.0), (0.25, 1.5), (1.0, 1.5), (1.0, 2.0)] {
            let r = rect(200.0, 200.0, 180.0, 80.0);
            let near = reach(blur, scale) as u32;
            let there = |x: u32, y: u32| (200 - near..380 + near).contains(&x) && (200 - near..280 + near).contains(&y);
            let draw = |beyond: u8| {
                let px: Vec<u8> = (0..w * h).flat_map(|i| if there(i % w, i / w) { [(i % 251) as u8, 90, 200, 255] } else { [beyond, beyond, beyond, 255] }).collect();
                reference(w, h, &px, LiquidParams { rect: r, radius: 24.0, scale, dark: true, accent: rgb(0x7aa2f7), tint_t: 0.2, blur, border_boost: 0.0 })
            };
            assert!(draw(0) == draw(255), "blur {blur}, scale {scale}");
        }
    }
}
