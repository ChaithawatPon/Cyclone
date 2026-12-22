//! Text and page pictures of a PDF through PDFKit, which ships with macOS. Called with plain Objective-C messages,
//! so there is no extra crate.

use std::path::Path;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::msg_send;
use objc2_foundation::{NSRect, NSSize, NSString, NSURL};

#[link(name = "PDFKit", kind = "framework")]
unsafe extern "C" {}

/// All text of the PDF, pages joined by PDFKit. A scan (pictures only) has none, which is an error.
pub fn text(path: &Path) -> Result<String, String> {
    // Runs on worker threads, which have no autorelease pool of their own.
    objc2::rc::autoreleasepool(|_| read(path))
}

/// Number of pages. Fails when PDFKit cannot open the file, so it doubles as a check that a PDF is not damaged.
pub fn page_count(path: &Path) -> Result<usize, String> {
    objc2::rc::autoreleasepool(|_| {
        let doc = open(path)?;
        Ok(unsafe { msg_send![&*doc, pageCount] })
    })
}

/// Size in points of every page, in order (the media box, turned pages not swapped back).
pub fn page_sizes(path: &Path) -> Result<Vec<(f64, f64)>, String> {
    objc2::rc::autoreleasepool(|_| {
        let doc = open(path)?;
        let count: usize = unsafe { msg_send![&*doc, pageCount] };
        (0..count)
            .map(|index| {
                let page: Option<Retained<AnyObject>> = unsafe { msg_send![&*doc, pageAtIndex: index] };
                let page = page.ok_or_else(|| format!("cannot read page {}", index + 1))?;
                let bounds: NSRect = unsafe { msg_send![&*page, boundsForBox: 0isize] };
                Ok((bounds.size.width, bounds.size.height))
            })
            .collect()
    })
}

fn open(path: &Path) -> Result<Retained<AnyObject>, String> {
    let class = AnyClass::get(c"PDFDocument").ok_or("PDFKit is not available")?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let doc: Option<Retained<AnyObject>> = unsafe {
        let alloc: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![alloc, initWithURL: &*url]
    };
    doc.ok_or_else(|| "cannot open the PDF".to_string())
}

fn read(path: &Path) -> Result<String, String> {
    let doc = open(path)?;
    let string: Option<Retained<NSString>> = unsafe { msg_send![&*doc, string] };
    let text = string.map(|s| s.to_string()).unwrap_or_default();
    if text.trim().is_empty() {
        return Err("the PDF has no text (a scan?)".into());
    }
    Ok(text)
}

/// Pixels per PDF point (72 per inch) for page pictures: 150 DPI.
const SCALE: f64 = 150.0 / 72.0;
/// JPEG quality, 0 to 1.
const JPEG_QUALITY: f64 = 0.9;

/// Render every page to JPEG (or PNG when `png`) bytes at 150 DPI on white, one page at a time so memory stays flat.
/// `sink(index, count, bytes)` gets the pages in order, `index` from 0. An error from the sink stops the run.
/// Fails when the PDF cannot be opened, is locked, or has no pages.
pub fn render_pages(path: &Path, png: bool, mut sink: impl FnMut(usize, usize, Vec<u8>) -> Result<(), String>) -> Result<(), String> {
    let doc = objc2::rc::autoreleasepool(|_| open(path))?;
    if unsafe { msg_send![&*doc, isLocked] } {
        return Err("the PDF is locked with a password".into());
    }
    let count: usize = unsafe { msg_send![&*doc, pageCount] };
    if count == 0 {
        return Err("the PDF has no pages".into());
    }
    for index in 0..count {
        // A pool per page: each page picture is freed before the next one is made.
        let bytes = objc2::rc::autoreleasepool(|_| page_image(&doc, index, png))?;
        sink(index, count, bytes)?;
    }
    Ok(())
}

/// One page as JPEG or PNG bytes.
fn page_image(doc: &AnyObject, index: usize, png: bool) -> Result<Vec<u8>, String> {
    let page: Option<Retained<AnyObject>> = unsafe { msg_send![doc, pageAtIndex: index] };
    let page = page.ok_or_else(|| format!("cannot read page {}", index + 1))?;
    // kPDFDisplayBoxMediaBox = 0. A page turned 90 or 270 degrees shows with width and height swapped.
    let bounds: NSRect = unsafe { msg_send![&*page, boundsForBox: 0isize] };
    let turned: isize = unsafe { msg_send![&*page, rotation] };
    let (w, h) = if turned % 180 == 0 { (bounds.size.width, bounds.size.height) } else { (bounds.size.height, bounds.size.width) };
    let size = NSSize::new((w * SCALE).round().max(1.0), (h * SCALE).round().max(1.0));
    // The thumbnail is drawn on a white page, so a transparent background does not turn black in JPEG.
    let image: Option<Retained<AnyObject>> = unsafe { msg_send![&*page, thumbnailOfSize: size, forBox: 0isize] };
    let image = image.ok_or_else(|| format!("cannot draw page {}", index + 1))?;
    let tiff: Option<Retained<AnyObject>> = unsafe { msg_send![&*image, TIFFRepresentation] };
    let rep_class = AnyClass::get(c"NSBitmapImageRep").ok_or("AppKit is not available")?;
    let rep: Option<Retained<AnyObject>> = tiff.and_then(|t| unsafe { msg_send![rep_class, imageRepWithData: &*t] });
    let rep = rep.ok_or_else(|| format!("cannot read the picture of page {}", index + 1))?;
    let number_class = AnyClass::get(c"NSNumber").ok_or("Foundation is not available")?;
    let dict_class = AnyClass::get(c"NSDictionary").ok_or("Foundation is not available")?;
    let quality: Retained<AnyObject> = unsafe { msg_send![number_class, numberWithDouble: JPEG_QUALITY] };
    let key = NSString::from_str("NSImageCompressionFactor");
    let props: Retained<AnyObject> = unsafe { msg_send![dict_class, dictionaryWithObject: &*quality, forKey: &*key] };
    // NSBitmapImageFileType: PNG = 4, JPEG = 3. PNG has no quality setting.
    let kind: usize = if png { 4 } else { 3 };
    let data: Option<Retained<AnyObject>> = unsafe { msg_send![&*rep, representationUsingType: kind, properties: &*props] };
    let data = data.ok_or_else(|| format!("cannot make the picture of page {}", index + 1))?;
    let len: usize = unsafe { msg_send![&*data, length] };
    let ptr: *const std::ffi::c_void = unsafe { msg_send![&*data, bytes] };
    if ptr.is_null() || len == 0 {
        return Err(format!("page {} gave an empty picture", index + 1));
    }
    Ok(unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) }.to_vec())
}
