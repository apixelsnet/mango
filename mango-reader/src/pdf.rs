//! Pages out of a PDF, in pure Rust. A page that is one JPEG and nothing else, as scans and
//! most comics are, is handed out as that JPEG; any other page is drawn.
//!
//! A PDF is held in memory whole while it is read, so only the last one is kept, and it is
//! let go of once nobody has turned a page for a while.

use crate::error::{AppError, Result};
use hayro::{
    hayro_interpret::InterpreterSettings,
    hayro_syntax::{
        content::ops::TypedInstruction,
        object::{dict::keys, Array, Name, Stream},
        page::{Page, Rotation},
        Pdf,
    },
    vello_cpu::color::palette::css::WHITE,
    PixmapSettings, RenderCache, RenderSettings,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant, SystemTime},
};

/// The largest PDF read: all of it goes into memory.
const MAX_FILE: u64 = 512 << 20;
/// How long a PDF stays in memory after its last page was read.
const IDLE: Duration = Duration::from_secs(120);
/// The short side of a page that is drawn, in pixels.
const SHORT_SIDE: f32 = 1600.0;
/// Limits on a drawn page, for long strips: its long side and its pixels.
const LONG_SIDE: f32 = 16_000.0;
const PIXELS: f32 = 30_000_000.0;
const QUALITY: u8 = 90;

type Stamp = (u64, Option<SystemTime>);

struct Held {
    path: PathBuf,
    stamp: Stamp,
    used: Instant,
    pdf: Pdf,
}

/// The PDF read last. Its lock is held while a page is made, so pages are drawn one at a time.
#[derive(Clone, Default)]
pub struct Pdfs(Arc<Mutex<Option<Held>>>);

impl Pdfs {
    pub fn count(&self, path: &Path) -> Result<usize> {
        self.with(path, |pdf| Ok(pdf.pages().len()))
    }

    pub fn page(&self, path: &Path, index: usize) -> Result<Vec<u8>> {
        self.with(path, |pdf| {
            let page = pdf.pages().get(index).ok_or_else(|| AppError::not_found("No such page"))?;
            match only_jpeg(page) {
                Some(jpeg) => Ok(jpeg),
                None => draw(page),
            }
        })
    }

    fn with<T>(&self, path: &Path, work: impl FnOnce(&Pdf) -> Result<T>) -> Result<T> {
        let meta = fs::metadata(path).map_err(|_| AppError::not_found("This chapter is no longer in the local folder"))?;
        let stamp = (meta.len(), meta.modified().ok());
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !slot.as_ref().is_some_and(|held| held.path == path && held.stamp == stamp) {
            if meta.len() > MAX_FILE {
                return Err(AppError::new(422, "too_large", "This PDF is larger than Mango reads (512 MB)"));
            }
            // The old one goes before the new one comes: two would be twice the memory.
            let idle = slot.take().is_none();
            let pdf = Pdf::new(fs::read(path)?).map_err(|e| match e {
                hayro::hayro_syntax::LoadPdfError::Decryption(_) => AppError::new(422, "locked_file", "This PDF is locked with a password"),
                hayro::hayro_syntax::LoadPdfError::Invalid => AppError::new(422, "broken_file", "This PDF is damaged or not a PDF"),
            })?;
            *slot = Some(Held { path: path.to_path_buf(), stamp, used: Instant::now(), pdf });
            if idle {
                let slot = Arc::downgrade(&self.0);
                std::thread::spawn(move || let_go(&slot));
            }
        }
        let held = slot.as_mut().ok_or_else(|| AppError::internal("no PDF is open"))?;
        held.used = Instant::now();
        work(&held.pdf)
    }
}

/// Empties the slot once its PDF has not been read for a while, and ends with it.
fn let_go(slot: &Weak<Mutex<Option<Held>>>) {
    loop {
        std::thread::sleep(IDLE / 4);
        let Some(slot) = slot.upgrade() else { return };
        let mut slot = slot.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_ref() {
            Some(held) if held.used.elapsed() < IDLE => {}
            _ => {
                *slot = None;
                return;
            }
        }
    }
}

/// The page's one JPEG, when the page is that picture from edge to edge and nothing else:
/// no turning, no text, no mask, plain gray or RGB. It is then sharper, smaller and quicker
/// than the page drawn.
fn only_jpeg(page: &Page) -> Option<Vec<u8>> {
    if !matches!(page.rotation(), Rotation::None) || page.raw().contains_key(keys::ANNOTS) {
        return None;
    }
    let mut at = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut saved = Vec::new();
    let mut found = None;
    let mut operations = page.typed_operations();
    while let Some(operation) = operations.next() {
        match operation {
            TypedInstruction::SaveState(_) => saved.push(at),
            TypedInstruction::RestoreState(_) => at = saved.pop().unwrap_or(at),
            TypedInstruction::Transform(t) => at = times([t.0.as_f64(), t.1.as_f64(), t.2.as_f64(), t.3.as_f64(), t.4.as_f64(), t.5.as_f64()], at),
            TypedInstruction::XObject(name) if found.is_none() => found = Some((page.resources().get_x_object(name.0)?, at)),
            _ => return None,
        }
    }
    let (image, [a, b, c, d, x, y]) = found?;
    let area = page.intersected_crop_box();
    let (width, height) = (area.x1 - area.x0, area.y1 - area.y0);
    let near = |is: f64, wanted: f64, of: f64| (is - wanted).abs() <= of * 0.01;
    let fills =
        near(a, width, width) && near(d, height, height) && near(b, 0.0, height) && near(c, 0.0, width) && near(x, area.x0, width) && near(y, area.y0, height);
    if !fills || width <= 0.0 || height <= 0.0 || !plain(&image) {
        return None;
    }
    let bytes = image.raw_data().into_owned();
    bytes.starts_with(&[0xff, 0xd8, 0xff]).then_some(bytes)
}

/// Whether an image is a JPEG a browser shows the way a PDF reader would.
fn plain(image: &Stream) -> bool {
    let dict = image.dict();
    let jpeg = |name: Name| &*name == b"DCTDecode";
    let one = match dict.get::<Array>(keys::FILTER) {
        Some(filters) => filters.raw_iter().count() == 1 && filters.flex_iter().next::<Name>().is_some_and(jpeg),
        None => dict.get::<Name>(keys::FILTER).is_some_and(jpeg),
    };
    if !one {
        return false;
    }
    if [keys::SMASK, keys::MASK, keys::DECODE, keys::IMAGE_MASK, keys::DECODE_PARMS].iter().any(|key| dict.contains_key(key)) {
        return false;
    }
    if let Some(name) = dict.get::<Name>(keys::COLORSPACE) {
        return [&b"DeviceRGB"[..], b"DeviceGray"].contains(&&*name);
    }
    // A color profile of three channels or one: near enough to sRGB and gray.
    let Some(space) = dict.get::<Array>(keys::COLORSPACE) else { return false };
    let mut parts = space.flex_iter();
    parts.next::<Name>().is_some_and(|name| &*name == b"ICCBased")
        && parts.next::<Stream>().and_then(|profile| profile.dict().get::<i32>(keys::N)).is_some_and(|n| n == 1 || n == 3)
}

/// `first`, then `then`: two transforms as a PDF writes them.
fn times(first: [f64; 6], then: [f64; 6]) -> [f64; 6] {
    let ([a, b, c, d, e, f], [p, q, r, s, t, u]) = (first, then);
    [a * p + b * r, a * q + b * s, c * p + d * r, c * q + d * s, e * p + f * r + t, e * q + f * s + u]
}

/// How much larger than its size in points a page is drawn. None for a page with no size.
fn scale(width: f32, height: f32) -> Option<f32> {
    let (short, long) = (width.min(height), width.max(height));
    // Both by themselves: `min` and `max` pass over a size that is no number.
    if !(width.is_finite() && height.is_finite() && short > 0.0) {
        return None;
    }
    let scale = (SHORT_SIDE / short).min(LONG_SIDE / long).min((PIXELS / (width * height)).sqrt());
    (scale * short >= 1.0).then_some(scale)
}

fn draw(page: &Page) -> Result<Vec<u8>> {
    let (width, height) = page.render_dimensions();
    let broken = || AppError::new(422, "broken_page", "This page of the PDF cannot be drawn");
    let scale = scale(width, height).ok_or_else(broken)?;
    let settings = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
    let pixmap = hayro::render(page, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &settings);
    // On white nothing is left see-through, so the fourth channel goes.
    let pixels: Vec<u8> = pixmap.data().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, QUALITY).encode(&pixels, pixmap.width(), pixmap.height(), jpeg_encoder::ColorType::Rgb).map_err(|_| broken())?;
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A PDF of one object after another, the first being the catalog.
    pub(crate) fn pdf(objects: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut at = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            at.push(out.len());
            out.extend(format!("{} 0 obj\n", i + 1).bytes());
            out.extend(object);
            out.extend(b"\nendobj\n");
        }
        let table = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
        for at in at {
            out.extend(format!("{at:010} 00000 n \n").bytes());
        }
        out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", objects.len() + 1).bytes());
        out
    }

    pub(crate) fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
        let mut out = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        out.extend(data);
        out.extend(b"\nendstream");
        out
    }

    pub(crate) fn jpeg() -> Vec<u8> {
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, 90).encode(&[200, 30, 30].repeat(64 * 96), 64, 96, jpeg_encoder::ColorType::Rgb).unwrap();
        out
    }

    /// Two pages: one that is a picture, one that is a blue box on white.
    pub(crate) fn book(jpeg: &[u8], first: &str) -> Vec<u8> {
        pdf(&[
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Contents 5 0 R /Resources << /XObject << /Im0 7 0 R >> >> >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Contents 6 0 R >>".to_vec(),
            stream("", first.as_bytes()),
            stream("", b"0 0 1 rg 0 0 200 150 re f"),
            stream("/Type /XObject /Subtype /Image /Width 64 /Height 96 /BitsPerComponent 8 /ColorSpace /DeviceRGB /Filter /DCTDecode", jpeg),
        ])
    }

    fn pixel(jpeg: &[u8], x: usize, y: usize) -> (u16, u16, [u8; 3]) {
        let mut decoder = jpeg_decoder::Decoder::new(jpeg);
        let pixels = decoder.decode().unwrap();
        let info = decoder.info().unwrap();
        let at = (y * info.width as usize + x) * 3;
        (info.width, info.height, [pixels[at], pixels[at + 1], pixels[at + 2]])
    }

    fn close(is: [u8; 3], wanted: [u8; 3]) -> bool {
        is.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) < 12)
    }

    #[test]
    fn a_page_that_is_a_picture_comes_as_it_is_and_others_are_drawn() {
        let dir = std::env::temp_dir().join(format!("mango-pdf-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (file, jpeg, pdfs) = (dir.join("book.pdf"), jpeg(), Pdfs::default());

        fs::write(&file, book(&jpeg, "q 100 0 0 150 0 0 cm 2 0 0 2 0 0 cm /Im0 Do Q")).unwrap();
        assert_eq!(pdfs.count(&file).unwrap(), 2);
        assert_eq!(pdfs.page(&file, 0).unwrap(), jpeg, "the picture itself, not a copy");

        let (width, height, top) = pixel(&pdfs.page(&file, 1).unwrap(), 800, 100);
        assert_eq!((width, height), (1600, 2400));
        assert!(close(top, [255, 255, 255]), "white where nothing is drawn: {top:?}");
        let (_, _, bottom) = pixel(&pdfs.page(&file, 1).unwrap(), 800, 2300);
        assert!(close(bottom, [0, 0, 255]), "a PDF counts from the bottom: {bottom:?}");
        assert!(pdfs.page(&file, 2).is_err());

        // A picture on half the page, or with something over it, is a page to draw.
        for (i, first) in ["q 200 0 0 150 0 0 cm /Im0 Do Q", "q 200 0 0 300 0 0 cm /Im0 Do Q 0 0 200 150 re f"].iter().enumerate() {
            let file = dir.join(format!("other-{i}.pdf"));
            fs::write(&file, book(&jpeg, first)).unwrap();
            let page = pdfs.page(&file, 0).unwrap();
            assert_ne!(page, jpeg);
            assert_eq!(pixel(&page, 0, 0).0, 1600);
        }

        fs::write(&file, b"not a PDF at all").unwrap();
        assert_eq!(pdfs.count(&file).unwrap_err().status, 422, "a changed file is read again, and a broken one is told of");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_drawn_page_stays_within_bounds() {
        assert_eq!(scale(200.0, 300.0), Some(8.0));
        let strip = scale(800.0, 20_000.0).unwrap();
        assert!((strip * 20_000.0 - LONG_SIDE).abs() < 1.0);
        let large = scale(5_000.0, 40_000.0).unwrap();
        assert!(large * large * 5_000.0 * 40_000.0 <= PIXELS * 1.01);
        assert_eq!(scale(0.0, 300.0), None);
        assert_eq!(scale(f32::NAN, 300.0), None);
        assert_eq!(scale(1.0, 1e9), None, "a line is no page");
    }
}
