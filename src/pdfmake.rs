//! Makes a PDF from pictures, one page per picture, through ImageIO and Core Graphics, which ship with macOS.
//! Called as C functions, so there is no extra crate.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSData, NSNumber, NSString, NSURL};

#[link(name = "ImageIO", kind = "framework")]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageSourceCreateWithURL(url: *const c_void, options: *const c_void) -> *const c_void;
    fn CGImageSourceCopyPropertiesAtIndex(source: *const c_void, index: usize, options: *const c_void) -> *const c_void;
    fn CGImageSourceCreateThumbnailAtIndex(source: *const c_void, index: usize, options: *const c_void) -> *const c_void;
    fn CGImageGetWidth(image: *const c_void) -> usize;
    fn CGImageGetHeight(image: *const c_void) -> usize;
    fn CGPDFContextCreateWithURL(url: *const c_void, media_box: *const c_void, aux: *const c_void) -> *const c_void;
    fn CGPDFContextBeginPage(context: *const c_void, page_dict: *const c_void);
    fn CGPDFContextEndPage(context: *const c_void);
    fn CGPDFContextClose(context: *const c_void);
    fn CGContextSetGrayFillColor(context: *const c_void, gray: f64, alpha: f64);
    fn CGContextFillRect(context: *const c_void, rect: Rect);
    fn CGContextDrawImage(context: *const c_void, rect: Rect, image: *const c_void);
    fn CFRelease(cf: *const c_void);
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Page size for the pictures. `Original` is each picture's own pixel size; the others fit the whole picture on
/// the page, centred, and turn the page landscape when the picture is wider than tall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSize {
    Original,
    A4,
    A5,
    A6,
}

impl PageSize {
    /// Portrait width and height in points (72 per inch), or None for `Original`.
    fn points(self) -> Option<(f64, f64)> {
        match self {
            PageSize::Original => None,
            PageSize::A4 => Some((595.0, 842.0)),
            PageSize::A5 => Some((420.0, 595.0)),
            PageSize::A6 => Some((298.0, 420.0)),
        }
    }
}

/// A picture read by ImageIO, turned by its EXIF orientation: `image` is a CGImage, `w` and `h` its size in pixels.
struct Picture {
    image: *const c_void,
    w: f64,
    h: f64,
}

/// Read every picture, in order. A picture that cannot be read fails with its file name.
fn load(paths: &[PathBuf]) -> Result<Vec<Picture>, String> {
    let mut out: Vec<Picture> = Vec::new();
    for path in paths {
        match load_one(path) {
            Ok(p) => out.push(p),
            Err(e) => {
                release(&out);
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                return Err(format!("cannot read {name}: {e}"));
            }
        }
    }
    Ok(out)
}

fn release(pictures: &[Picture]) {
    for p in pictures {
        unsafe { CFRelease(p.image) };
    }
}

fn load_one(path: &Path) -> Result<Picture, String> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let source = unsafe { CGImageSourceCreateWithURL(&*url as *const NSURL as *const c_void, std::ptr::null()) };
    if source.is_null() {
        return Err("not a picture ImageIO can open".into());
    }
    let result = picture_from(source);
    unsafe { CFRelease(source) };
    result
}

fn picture_from(source: *const c_void) -> Result<Picture, String> {
    // The pixel size from the file's properties, used to ask for a full-size copy turned by EXIF orientation.
    let props = unsafe { CGImageSourceCopyPropertiesAtIndex(source, 0, std::ptr::null()) };
    if props.is_null() {
        return Err("no picture data".into());
    }
    let number = |key: &str| -> Option<usize> {
        let value: Option<Retained<NSNumber>> = unsafe { msg_send![props as *const AnyObject, objectForKey: &*NSString::from_str(key)] };
        value.map(|n| n.as_usize())
    };
    let (pw, ph) = (number("PixelWidth"), number("PixelHeight"));
    unsafe { CFRelease(props) };
    let max = pw.zip(ph).map(|(w, h)| w.max(h)).filter(|m| *m > 0).ok_or("the picture has no size")?;

    let options = thumbnail_options(max)?;
    let image = unsafe { CGImageSourceCreateThumbnailAtIndex(source, 0, &*options as *const AnyObject as *const c_void) };
    if image.is_null() {
        return Err("cannot decode the picture".into());
    }
    let (w, h) = unsafe { (CGImageGetWidth(image) as f64, CGImageGetHeight(image) as f64) };
    if w == 0.0 || h == 0.0 {
        unsafe { CFRelease(image) };
        return Err("the picture is empty".into());
    }
    Ok(Picture { image, w, h })
}

/// Options for a full-size thumbnail with the EXIF orientation applied.
fn thumbnail_options(max: usize) -> Result<Retained<AnyObject>, String> {
    let dict_class = AnyClass::get(c"NSMutableDictionary").ok_or("Foundation is not available")?;
    let dict: Retained<AnyObject> = unsafe { msg_send![dict_class, new] };
    let yes: Retained<NSNumber> = NSNumber::new_bool(true);
    let size: Retained<NSNumber> = NSNumber::new_usize(max);
    for (key, value) in [
        ("kCGImageSourceCreateThumbnailWithTransform", &*yes as &AnyObject),
        ("kCGImageSourceCreateThumbnailFromImageAlways", &*yes as &AnyObject),
        ("kCGImageSourceThumbnailMaxPixelSize", &*size as &AnyObject),
    ] {
        let _: () = unsafe { msg_send![&*dict, setObject: value, forKey: &*NSString::from_str(key)] };
    }
    Ok(dict)
}

/// Write one PDF to `out` (which must not exist yet): a page per picture, in order. Every picture is read before
/// anything is written, so a bad input never leaves a partial file behind.
pub fn write_pdf(images: &[PathBuf], size: PageSize, out: &Path) -> Result<(), String> {
    if images.is_empty() {
        return Err("no pictures to put in a PDF".into());
    }
    for image in images {
        crate::local::ensure_local(image)?;
    }
    let pictures = load(images)?;
    // Worker threads have no autorelease pool; the objects made while drawing are freed when this one ends.
    let result = objc2::rc::autoreleasepool(|_| draw(&pictures, size, out));
    release(&pictures);
    result
}

fn draw(pictures: &[Picture], size: PageSize, out: &Path) -> Result<(), String> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&out.to_string_lossy()));
    let ctx = unsafe { CGPDFContextCreateWithURL(&*url as *const NSURL as *const c_void, std::ptr::null(), std::ptr::null()) };
    if ctx.is_null() {
        return Err(format!("cannot write {}", out.display()));
    }
    for p in pictures {
        let (pw, ph) = match size.points() {
            None => (p.w, p.h),
            Some((w, h)) if p.w > p.h => (h, w),
            Some(page) => page,
        };
        // Fit the whole picture on the page, centred, never cropped. Original keeps the picture at scale 1.
        let scale = (pw / p.w).min(ph / p.h);
        let (w, h) = (p.w * scale, p.h * scale);
        let page = Rect { x: 0.0, y: 0.0, w: pw, h: ph };
        let placed = Rect { x: (pw - w) / 2.0, y: (ph - h) / 2.0, w, h };
        let media = NSData::with_bytes(unsafe { std::slice::from_raw_parts((&page as *const Rect).cast::<u8>(), std::mem::size_of::<Rect>()) });
        let key = NSString::from_str("MediaBox");
        let dict_class = AnyClass::get(c"NSDictionary").ok_or("Foundation is not available")?;
        let dict: Retained<AnyObject> = unsafe { msg_send![dict_class, dictionaryWithObject: &*media, forKey: &*key] };
        unsafe {
            CGPDFContextBeginPage(ctx, &*dict as *const AnyObject as *const c_void);
            CGContextSetGrayFillColor(ctx, 1.0, 1.0);
            CGContextFillRect(ctx, page);
            CGContextDrawImage(ctx, placed, p.image);
            CGPDFContextEndPage(ctx);
        }
    }
    unsafe {
        CGPDFContextClose(ctx);
        CFRelease(ctx);
    }
    Ok(())
}

/// The pictures in file-name order, whatever order the drop gave them: case-insensitive, digit runs compared as
/// numbers ("shot 2" before "shot 10"). Finder does not keep the click order.
pub fn in_name_order(images: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = images.to_vec();
    out.sort_by(|a, b| {
        let (na, nb) = (name_of(a), name_of(b));
        natural_cmp(&na, &nb).then_with(|| a.cmp(b))
    });
    out
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Compare two names: lower case, and each run of digits as one number.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let (na, nb) = (digits(&mut x), digits(&mut y));
                let (na, nb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                match na.len().cmp(&nb.len()).then_with(|| na.cmp(nb)) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (Some(c), Some(d)) => {
                x.next();
                y.next();
                match c.cmp(&d) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
        }
    }
}

/// Take the run of digits at the front of `it`.
fn digits(it: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut out = String::new();
    while let Some(c) = it.next_if(|c| c.is_ascii_digit()) {
        out.push(c);
    }
    out
}

/// Make `<stem>-merged.pdf` next to the first picture (`<stem>-merged 2.pdf`... when taken) from all of `images`.
pub fn merge_pdf(images: &[PathBuf], size: PageSize) -> Result<PathBuf, String> {
    let ordered = in_name_order(images);
    let first = ordered.first().ok_or("no pictures to merge")?;
    publish(&ordered, size, first, "-merged")
}

/// Make `<stem>.pdf` next to one picture (`<stem> 2.pdf`... when taken).
pub fn image_pdf(image: &Path, size: PageSize) -> Result<PathBuf, String> {
    publish(std::slice::from_ref(&image.to_path_buf()), size, image, "")
}

/// Write to a hidden temp file in the same folder, then hard-link it to the first free name. A link never overwrites,
/// and the temp file is always removed.
fn publish(images: &[PathBuf], size: PageSize, first: &Path, suffix: &str) -> Result<PathBuf, String> {
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = first.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let stem = first.file_stem().and_then(|s| s.to_str()).unwrap_or("converted");
    let tmp = dir.join(format!(".cyclone-pdf-{}-{}.part", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    if let Err(e) = write_pdf(images, size, &tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let mut n = 1;
    let result = loop {
        let name = if n == 1 { format!("{stem}{suffix}.pdf") } else { format!("{stem}{suffix} {n}.pdf") };
        let out = dir.join(name);
        match std::fs::hard_link(&tmp, &out) {
            Ok(()) => break Ok(out),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => break Err(format!("cannot write {}: {e}", out.display())),
        }
    };
    let _ = std::fs::remove_file(&tmp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdftext;
    use crate::convert::tests::TINY_PNG;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cyclone-pdfmake-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A picture of the given pixel size, made from a 1x1 PNG by sips. `name` decides the format.
    fn picture(d: &Path, name: &str, w: u32, h: u32) -> PathBuf {
        let base = d.join(format!(".base-{name}.png"));
        std::fs::write(&base, TINY_PNG).unwrap();
        let format = match Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("") {
            "jpg" | "jpeg" => "jpeg",
            "tif" | "tiff" => "tiff",
            "heic" => "heic",
            "gif" => "gif",
            "bmp" => "bmp",
            _ => "png",
        };
        let out = d.join(name);
        let tmp = d.join(format!(".sized-{name}.png"));
        let ok = std::process::Command::new("/usr/bin/sips").args(["-z", &h.to_string(), &w.to_string()]).arg(&base).arg("--out").arg(&tmp).status().unwrap().success();
        assert!(ok, "sips resize");
        let ok = std::process::Command::new("/usr/bin/sips").args(["-s", "format", format]).arg(&tmp).arg("--out").arg(&out).status().unwrap().success();
        assert!(ok, "sips format {format}");
        out
    }

    fn sizes(path: &Path) -> Vec<(f64, f64)> {
        pdftext::page_sizes(path).unwrap()
    }

    #[test]
    fn original_pages_are_each_picture_in_drag_order() {
        let d = dir("original");
        let a = picture(&d, "a.png", 40, 20);
        let b = picture(&d, "b.jpg", 10, 30);
        let out = d.join("out.pdf");
        write_pdf(&[a, b], PageSize::Original, &out).unwrap();
        assert_eq!(sizes(&out), vec![(40.0, 20.0), (10.0, 30.0)]);
    }

    #[test]
    fn a4_turns_landscape_for_a_wide_picture_and_stays_portrait_for_a_tall_one() {
        let d = dir("a4");
        let wide = picture(&d, "wide.png", 400, 200);
        let tall = picture(&d, "tall.png", 100, 300);
        let out = d.join("out.pdf");
        write_pdf(&[wide, tall], PageSize::A4, &out).unwrap();
        assert_eq!(sizes(&out), vec![(842.0, 595.0), (595.0, 842.0)]);
    }

    #[test]
    fn a5_and_a6_use_their_own_sizes() {
        let d = dir("a56");
        let tall = picture(&d, "tall.png", 100, 300);
        let a5 = d.join("a5.pdf");
        let a6 = d.join("a6.pdf");
        write_pdf(std::slice::from_ref(&tall), PageSize::A5, &a5).unwrap();
        write_pdf(std::slice::from_ref(&tall), PageSize::A6, &a6).unwrap();
        assert_eq!(sizes(&a5), vec![(420.0, 595.0)]);
        assert_eq!(sizes(&a6), vec![(298.0, 420.0)]);
    }

    #[test]
    fn a_single_picture_makes_a_named_pdf_at_a_chosen_size() {
        let d = dir("single");
        let a = picture(&d, "a.png", 100, 100);
        let out = image_pdf(&a, PageSize::A4).unwrap();
        assert_eq!(out, d.join("a.pdf"));
        assert_eq!(sizes(&out), vec![(595.0, 842.0)]);
        // A second one takes the next free name and the first is untouched.
        assert_eq!(image_pdf(&a, PageSize::A4).unwrap(), d.join("a 2.pdf"));
    }

    #[test]
    fn merge_names_the_pdf_after_the_first_picture_and_never_overwrites() {
        let d = dir("names");
        let a = picture(&d, "a.png", 40, 20);
        let b = picture(&d, "b.jpg", 10, 30);
        let before = std::fs::read(&a).unwrap();
        let first = merge_pdf(&[a.clone(), b.clone()], PageSize::Original).unwrap();
        // Named after the first picture in name order ("a"), whatever the drag order, so the reversed drag collides.
        let reversed = merge_pdf(&[b.clone(), a.clone()], PageSize::Original).unwrap();
        let third = merge_pdf(&[a.clone(), b.clone()], PageSize::Original).unwrap();
        assert_eq!(first, d.join("a-merged.pdf"));
        assert_eq!(reversed, d.join("a-merged 2.pdf"));
        assert_eq!(third, d.join("a-merged 3.pdf"));
        assert_eq!(sizes(&first), vec![(40.0, 20.0), (10.0, 30.0)]);
        assert_eq!(sizes(&reversed), vec![(40.0, 20.0), (10.0, 30.0)]);
        assert_eq!(std::fs::read(&a).unwrap(), before, "source changed");
        // No temp file is left behind.
        let leftovers: Vec<_> = std::fs::read_dir(&d).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with(".cyclone-pdf")).collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn an_unreadable_picture_leaves_no_file_and_is_named() {
        let d = dir("bad");
        let a = picture(&d, "a.png", 40, 20);
        let bad = d.join("bad.png");
        std::fs::write(&bad, b"this is not a picture").unwrap();
        let err = merge_pdf(&[a, bad], PageSize::Original).unwrap_err();
        assert!(err.contains("bad.png"), "{err}");
        let names: Vec<String> = std::fs::read_dir(&d).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(names.iter().all(|n| !n.ends_with(".pdf") && !n.starts_with(".cyclone-pdf")), "{names:?}");
    }

    #[test]
    fn merges_mixed_new_image_types() {
        let d = dir("types");
        let tif = picture(&d, "t.tif", 30, 30);
        let bmp = picture(&d, "b.bmp", 20, 10);
        let gif = picture(&d, "g.gif", 5, 5);
        let heic = picture(&d, "h.heic", 12, 8);
        let out = merge_pdf(&[tif, bmp, gif, heic], PageSize::Original).unwrap();
        // Name order: b.bmp, g.gif, h.heic, t.tif.
        assert_eq!(sizes(&out), vec![(20.0, 10.0), (5.0, 5.0), (12.0, 8.0), (30.0, 30.0)]);
    }

    #[test]
    fn names_sort_numbers_as_numbers_and_ignore_case() {
        let p = |n: &str| PathBuf::from(format!("/x/{n}"));
        let got: Vec<String> = in_name_order(&[p("shot 10.png"), p("Shot 2.png"), p("a.png"), p("shot 1.png")])
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(got, ["a.png", "shot 1.png", "Shot 2.png", "shot 10.png"]);
    }

    #[test]
    fn merge_follows_name_order_whatever_the_drag_order() {
        let d = dir("nameorder");
        let ten = picture(&d, "shot 10.png", 10, 10);
        let two = picture(&d, "Shot 2.png", 20, 20);
        let one = picture(&d, "shot 1.png", 30, 30);
        // Dragged in the order Finder gave, which is not name order.
        let out = merge_pdf(&[ten, two, one], PageSize::Original).unwrap();
        assert_eq!(out, d.join("shot 1-merged.pdf"));
        assert_eq!(sizes(&out), vec![(30.0, 30.0), (20.0, 20.0), (10.0, 10.0)]);
    }
}
