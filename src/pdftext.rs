//! Text of a PDF through PDFKit, which ships with macOS. Called with plain Objective-C messages,
//! so there is no extra crate.

use std::path::Path;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::msg_send;
use objc2_foundation::{NSString, NSURL};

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
