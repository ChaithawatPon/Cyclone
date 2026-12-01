//! File kinds Cyclone understands and which targets each one offers on the wheel.

use crate::tools::Tools;
use std::path::Path;

/// Most slices the wheel shows. More would be too small to hit.
pub const MAX_SLICES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
    Docx,
    Xlsx,
    Pptx,
    Pdf,
    Txt,
    Rtf,
    Html,
    Csv,
    Json,
}

impl Kind {
    pub fn from_path(path: &Path) -> Option<Kind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "png" => Kind::Png,
            "jpg" | "jpeg" => Kind::Jpeg,
            "docx" => Kind::Docx,
            "xlsx" => Kind::Xlsx,
            "pptx" => Kind::Pptx,
            "pdf" => Kind::Pdf,
            "txt" => Kind::Txt,
            "rtf" => Kind::Rtf,
            "html" | "htm" => Kind::Html,
            "csv" => Kind::Csv,
            "json" => Kind::Json,
            _ => return None,
        })
    }

    pub fn extension(self) -> &'static str {
        match self {
            Kind::Png => "png",
            Kind::Jpeg => "jpg",
            Kind::Docx => "docx",
            Kind::Xlsx => "xlsx",
            Kind::Pptx => "pptx",
            Kind::Pdf => "pdf",
            Kind::Txt => "txt",
            Kind::Rtf => "rtf",
            Kind::Html => "html",
            Kind::Csv => "csv",
            Kind::Json => "json",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Png => "PNG",
            Kind::Jpeg => "JPEG",
            Kind::Docx => "DOCX",
            Kind::Xlsx => "XLSX",
            Kind::Pptx => "PPTX",
            Kind::Pdf => "PDF",
            Kind::Txt => "TXT",
            Kind::Rtf => "RTF",
            Kind::Html => "HTML",
            Kind::Csv => "CSV",
            Kind::Json => "JSON",
        }
    }

    pub fn is_image(self) -> bool {
        matches!(self, Kind::Png | Kind::Jpeg)
    }

    /// Name `textutil -convert` expects. Only the kinds textutil reads and writes have one.
    pub fn textutil_name(self) -> Option<&'static str> {
        match self {
            Kind::Txt => Some("txt"),
            Kind::Rtf => Some("rtf"),
            Kind::Html => Some("html"),
            Kind::Docx => Some("docx"),
            _ => None,
        }
    }

    /// Name `sips -s format` expects when writing this kind. Only used for image sources.
    pub fn sips_name(self) -> Option<&'static str> {
        match self {
            Kind::Png => Some("png"),
            Kind::Jpeg => Some("jpeg"),
            Kind::Pdf => Some("pdf"),
            _ => None,
        }
    }

    /// Slices the wheel shows for a dragged file of this kind, most useful first.
    /// Never its own kind, never more than `MAX_SLICES`.
    pub fn targets(self, _tools: Tools) -> Vec<Kind> {
        let mut all: Vec<Kind> = match self {
            Kind::Png => vec![Kind::Jpeg, Kind::Pdf],
            Kind::Jpeg => vec![Kind::Png, Kind::Pdf],
            Kind::Docx => vec![Kind::Pdf, Kind::Rtf, Kind::Txt, Kind::Html],
            Kind::Xlsx | Kind::Pptx => vec![Kind::Pdf],
            Kind::Txt => vec![Kind::Rtf, Kind::Html, Kind::Docx, Kind::Pdf],
            Kind::Rtf => vec![Kind::Txt, Kind::Html, Kind::Docx, Kind::Pdf],
            Kind::Html => vec![Kind::Txt, Kind::Rtf, Kind::Docx, Kind::Pdf],
            Kind::Csv => vec![Kind::Json],
            Kind::Json => vec![Kind::Csv],
            Kind::Pdf => vec![],
        };
        all.truncate(MAX_SLICES);
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Kind; 11] = [
        Kind::Png,
        Kind::Jpeg,
        Kind::Docx,
        Kind::Xlsx,
        Kind::Pptx,
        Kind::Pdf,
        Kind::Txt,
        Kind::Rtf,
        Kind::Html,
        Kind::Csv,
        Kind::Json,
    ];

    #[test]
    fn detects_kind_case_insensitively() {
        assert_eq!(Kind::from_path(Path::new("a/B.JPG")), Some(Kind::Jpeg));
        assert_eq!(Kind::from_path(Path::new("x.tiff")), None);
    }

    #[test]
    fn gif_and_heic_are_gone() {
        assert_eq!(Kind::from_path(Path::new("a.gif")), None);
        assert_eq!(Kind::from_path(Path::new("a.heic")), None);
    }

    #[test]
    fn never_offers_own_kind_and_stays_capped() {
        for k in ALL {
            let t = k.targets(Tools::default());
            assert!(!t.contains(&k));
            assert!(t.len() <= MAX_SLICES);
        }
    }

    #[test]
    fn images_offer_the_other_image_and_pdf() {
        assert_eq!(Kind::Png.targets(Tools::default()), vec![Kind::Jpeg, Kind::Pdf]);
        assert_eq!(Kind::Jpeg.targets(Tools::default()), vec![Kind::Png, Kind::Pdf]);
    }

    #[test]
    fn text_kinds_offer_each_other_and_pdf() {
        assert_eq!(Kind::Txt.targets(Tools::default()), vec![Kind::Rtf, Kind::Html, Kind::Docx, Kind::Pdf]);
        assert_eq!(Kind::Csv.targets(Tools::default()), vec![Kind::Json]);
        assert_eq!(Kind::Json.targets(Tools::default()), vec![Kind::Csv]);
    }

    #[test]
    fn documents_only_offer_pdf() {
        assert_eq!(Kind::Pptx.targets(Tools::default()), vec![Kind::Pdf]);
        assert!(Kind::Pdf.targets(Tools::default()).is_empty());
    }
}
