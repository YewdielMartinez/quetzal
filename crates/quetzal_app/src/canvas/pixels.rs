//! A decoded picture as the element shows it: cropped, mirrored, turned (gpui cannot) and faded,
//! in the BGRA gpui paints. Pure; run it off the UI thread.

use eco_export::DecodedImage;

/// The largest side of a turned picture.
const MAX_SIDE: f64 = 4096.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// The part that shows, as fractions of the picture: x, y, width, height.
    pub crop: [f64; 4],
    pub flip: [bool; 2],
    /// Radians.
    pub angle: f64,
    /// The size of the element's box, which a turned picture is stretched to before turning.
    pub size: [f64; 2],
    /// 0 to 1.
    pub opacity: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            crop: [0.0, 0.0, 1.0, 1.0],
            flip: [false; 2],
            angle: 0.0,
            size: [1.0, 1.0],
            opacity: 1.0,
        }
    }
}

/// Width, height and straight BGRA pixels of what shows. A turned picture fills the upright box
/// around the turned element, transparent outside it.
pub fn shown(source: &DecodedImage, look: &Look) -> (u32, u32, Vec<u8>) {
    if look.angle == 0.0 {
        upright(source, look)
    } else {
        turned(source, look)
    }
}

/// The crop in whole pixels: x, y, width, height, never empty and never outside.
fn area(source: &DecodedImage, crop: [f64; 4]) -> [u32; 4] {
    let axis = |from: f64, length: f64, side: u32| {
        let side = side.max(1);
        let start = (from * f64::from(side)).round().max(0.0) as u32;
        let start = start.min(side - 1);
        let span = (length * f64::from(side)).round().max(1.0) as u32;
        (start, span.min(side - start))
    };
    let (x, w) = axis(crop[0], crop[2], source.width);
    let (y, h) = axis(crop[1], crop[3], source.height);
    [x, y, w, h]
}

fn upright(source: &DecodedImage, look: &Look) -> (u32, u32, Vec<u8>) {
    let [x, y, w, h] = area(source, look.crop);
    let stride = source.width as usize * 4;
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for row in 0..h {
        let row = if look.flip[1] { h - 1 - row } else { row };
        let start = (y + row) as usize * stride + x as usize * 4;
        let Some(line) = source.rgba.get(start..start + w as usize * 4) else {
            return (0, 0, Vec::new());
        };
        let (pixels, _) = line.as_chunks::<4>();
        let mut push = |p: &[u8; 4]| {
            out.extend([p[2], p[1], p[0], faded(f32::from(p[3]), look.opacity)]);
        };
        if look.flip[0] {
            pixels.iter().rev().for_each(&mut push);
        } else {
            pixels.iter().for_each(&mut push);
        }
    }
    (w, h, out)
}

fn faded(alpha: f32, by: f32) -> u8 {
    (alpha * by.clamp(0.0, 1.0)).round() as u8
}

/// The colour between the four pixels around `(x, y)`, which stay inside the picture.
fn sample(source: &DecodedImage, x: f64, y: f64) -> [f32; 4] {
    let (w, h) = (source.width as usize, source.height as usize);
    let x = (x - 0.5).clamp(0.0, (w - 1) as f64);
    let y = (y - 0.5).clamp(0.0, (h - 1) as f64);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let at = |x: usize, y: usize, c: usize| {
        f32::from(source.rgba.get((y * w + x) * 4 + c).copied().unwrap_or(0))
    };
    std::array::from_fn(|c| {
        let top = at(x0, y0, c) * (1.0 - fx) + at(x1, y0, c) * fx;
        let bottom = at(x0, y1, c) * (1.0 - fx) + at(x1, y1, c) * fx;
        top * (1.0 - fy) + bottom * fy
    })
}

fn turned(source: &DecodedImage, look: &Look) -> (u32, u32, Vec<u8>) {
    let [ew, eh] = look.size.map(|v| v.abs().max(1e-3));
    let [cx, cy, cw, ch] = look.crop;
    let (sw, sh) = (f64::from(source.width), f64::from(source.height));
    if source.width == 0 || source.height == 0 {
        return (0, 0, Vec::new());
    }
    let (sin, cos) = look.angle.sin_cos();
    let outer = [
        ew * cos.abs() + eh * sin.abs(),
        ew * sin.abs() + eh * cos.abs(),
    ];
    // Output pixels per scene unit: as fine as the picture, within the limit.
    let scale = (sw * cw / ew)
        .max(sh * ch / eh)
        .min(MAX_SIDE / outer[0].max(outer[1]));
    let [w, h] = outer.map(|v| (v * scale).round().clamp(1.0, MAX_SIDE) as u32);
    let mut out = vec![0; w as usize * h as usize * 4];
    let (rows, _) = out.as_chunks_mut::<4>();
    for (i, pixel) in rows.iter_mut().enumerate() {
        let (px, py) = ((i % w as usize) as f64, (i / w as usize) as f64);
        let dx = (px + 0.5 - f64::from(w) / 2.0) / scale;
        let dy = (py + 0.5 - f64::from(h) / 2.0) / scale;
        // Turned back into the element's box, from its centre.
        let ex = dx * cos + dy * sin;
        let ey = dy * cos - dx * sin;
        // How much of the pixel is inside, for a soft edge.
        let inside = |v: f64, half: f64| ((half - v.abs()) * scale + 0.5).clamp(0.0, 1.0);
        let coverage = inside(ex, ew / 2.0) * inside(ey, eh / 2.0);
        if coverage <= 0.0 {
            continue;
        }
        let along = |v: f64, length: f64, flip: bool| {
            let t = (v / length + 0.5).clamp(0.0, 1.0);
            if flip {
                1.0 - t
            } else {
                t
            }
        };
        let u = cx + along(ex, ew, look.flip[0]) * cw;
        let v = cy + along(ey, eh, look.flip[1]) * ch;
        let [r, g, b, a] = sample(source, u * sw, v * sh);
        let alpha = faded(a * coverage as f32, look.opacity);
        *pixel = [b.round() as u8, g.round() as u8, r.round() as u8, alpha];
    }
    (w, h, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red, green on the first row; blue, white on the second.
    fn four() -> DecodedImage {
        let rgba = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 255, 255],
        ]
        .concat();
        DecodedImage {
            width: 2,
            height: 2,
            rgba,
            natural_width: 2,
            natural_height: 2,
        }
    }

    fn first(out: &[u8]) -> [u8; 4] {
        [out[0], out[1], out[2], out[3]]
    }

    #[test]
    fn upright_pictures_are_cropped_mirrored_and_faded_as_bgra() {
        let (w, h, out) = shown(&four(), &Look::default());
        assert_eq!((w, h, first(&out)), (2, 2, [0, 0, 255, 255]));
        let flipped = |flip| {
            let look = Look {
                flip,
                ..Look::default()
            };
            first(&shown(&four(), &look).2)
        };
        assert_eq!(flipped([true, false]), [0, 255, 0, 255]);
        assert_eq!(flipped([false, true]), [255, 0, 0, 255]);
        let look = Look {
            crop: [0.5, 0.5, 0.5, 0.5],
            opacity: 0.5,
            ..Look::default()
        };
        assert_eq!(shown(&four(), &look), (1, 1, vec![255, 255, 255, 128]));
        // A crop beyond the picture still gives a pixel of it.
        let look = Look {
            crop: [3.0, 3.0, 2.0, 2.0],
            ..Look::default()
        };
        assert_eq!(shown(&four(), &look).0, 1);
    }

    #[test]
    fn turned_pictures_fill_the_box_around_them() {
        let red = DecodedImage {
            width: 40,
            height: 20,
            rgba: [255, 0, 0, 255].repeat(800),
            natural_width: 40,
            natural_height: 20,
        };
        let look = Look {
            angle: std::f64::consts::FRAC_PI_2,
            size: [40.0, 20.0],
            ..Look::default()
        };
        let (w, h, out) = shown(&red, &look);
        assert_eq!((w, h), (20, 40));
        assert_eq!(first(&out), [0, 0, 255, 255]);
        let look = Look { angle: 0.5, ..look };
        let (w, h, out) = shown(&red, &look);
        assert!(w > 40 && h > 20, "{w} {h}");
        // The corners of the outer box are outside the turned element.
        assert_eq!(out[3], 0);
        let middle = (h / 2 * w + w / 2) as usize * 4;
        assert_eq!(out[middle..middle + 4], [0, 0, 255, 255]);
    }
}
