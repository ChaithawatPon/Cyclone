//! Icon artwork for the Wheel. The SVGs in `icon_art.rs` are drawn through NSImage; each one is parsed once and cached.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_app_kit::{NSCompositingOperation, NSImage};
use objc2_foundation::{NSData, NSPoint, NSRect, NSSize};

use crate::icon_art::{ART, TINT};

/// The page-size choices of the ring beside a PDF slice. ORIGINAL is the picture's own frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Original,
    A4,
    A5,
    A6,
}

/// Name without spaces, so the slice label "MERGE PDF" finds the art "MERGEPDF".
fn key(name: &str) -> String {
    name.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Index of the art for `name` in `ART`.
fn art_index(name: &str) -> Option<usize> {
    let k = key(name);
    ART.iter().position(|(n, _)| key(n) == k)
}

thread_local! {
    /// Parsed images by index into `ART`. The Wheel redraws 60 times a second, so each SVG is parsed once.
    static CACHE: RefCell<HashMap<usize, Retained<NSImage>>> = RefCell::new(HashMap::new());
}

fn image(index: usize) -> Option<Retained<NSImage>> {
    CACHE.with(|cache| {
        if let Some(img) = cache.borrow().get(&index) {
            return Some(img.clone());
        }
        let data = NSData::with_bytes(ART[index].1.as_bytes());
        let img = NSImage::initWithData(NSImage::alloc(), &data)?;
        cache.borrow_mut().insert(index, img.clone());
        Some(img)
    })
}

/// Draws the art named `name` (a slice label or a page size), centred on `center`, `size` points square.
pub fn draw(name: &str, center: NSPoint, size: f64) {
    let Some(img) = art_index(name).and_then(image) else { return };
    let origin = NSPoint::new(center.x - size / 2.0, center.y - size / 2.0);
    let rect = NSRect::new(origin, NSSize::new(size, size));
    img.drawInRect_fromRect_operation_fraction(rect, NSRect::ZERO, NSCompositingOperation::SourceOver, 1.0);
}

/// Pastel slice fill of `name` (0 to 1 per channel), from `TINT`.
pub fn tint(name: &str) -> Option<(f64, f64, f64)> {
    let k = key(name);
    TINT.iter().find(|(n, _)| key(n) == k).map(|(_, c)| {
        let c = *c;
        (((c >> 16) & 0xff) as f64 / 255.0, ((c >> 8) & 0xff) as f64 / 255.0, (c & 0xff) as f64 / 255.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_slice_label_has_art_and_tint() {
        let labels = [
            "PNG", "JPEG", "PDF", "SINGLE PDF", "DOCX", "XLSX", "PPTX", "ODT", "ODP", "TXT", "RTF", "HTML", "MD",
            "CSV", "JSON", "MP3", "M4A", "WAV", "MP4", "MOV", "CUTOUT", "MERGE PDF", "AIRDROP",
        ];
        for label in labels {
            assert!(art_index(label).is_some(), "{label} has no art");
            assert!(tint(label).is_some(), "{label} has no tint");
        }
    }

    #[test]
    fn page_sizes_have_art() {
        for page in ["ORIGINAL", "A4", "A5", "A6"] {
            assert!(art_index(page).is_some(), "{page} has no art");
        }
    }

    #[test]
    fn spaced_label_finds_unspaced_art() {
        assert_eq!(art_index("MERGE PDF"), art_index("MERGEPDF"));
        assert_eq!(art_index("SINGLE PDF"), art_index("SINGLEPDF"));
    }
}
