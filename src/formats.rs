//! File kinds Cyclone understands and which targets each one offers on the wheel.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
    Heic,
    Gif,
    Docx,
    Xlsx,
    Pptx,
    Pdf,
}

impl Kind {
    pub fn from_path(path: &Path) -> Option<Kind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "png" => Kind::Png,
            "jpg" | "jpeg" => Kind::Jpeg,
            "heic" => Kind::Heic,
            "gif" => Kind::Gif,
            "docx" => Kind::Docx,
            "xlsx" => Kind::Xlsx,
            "pptx" => Kind::Pptx,
            "pdf" => Kind::Pdf,
            _ => return None,
        })
    }

    pub fn extension(self) -> &'static str {
        match self {
            Kind::Png => "png",
            Kind::Jpeg => "jpg",
            Kind::Heic => "heic",
            Kind::Gif => "gif",
            Kind::Docx => "docx",
            Kind::Xlsx => "xlsx",
            Kind::Pptx => "pptx",
            Kind::Pdf => "pdf",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Png => "PNG",
            Kind::Jpeg => "JPEG",
            Kind::Heic => "HEIC",
            Kind::Gif => "GIF",
            Kind::Docx => "DOCX",
            Kind::Xlsx => "XLSX",
            Kind::Pptx => "PPTX",
            Kind::Pdf => "PDF",
        }
    }

    /// Name `sips -s format` expects. Only image kinds have one.
    pub fn sips_name(self) -> Option<&'static str> {
        match self {
            Kind::Png => Some("png"),
            Kind::Jpeg => Some("jpeg"),
            Kind::Heic => Some("heic"),
            Kind::Gif => Some("gif"),
            _ => None,
        }
    }

    /// Slices the wheel shows for a dragged file of this kind. Never its own kind.
    pub fn targets(self) -> &'static [Kind] {
        match self {
            Kind::Png => &[Kind::Jpeg, Kind::Heic, Kind::Gif],
            Kind::Jpeg => &[Kind::Png, Kind::Heic, Kind::Gif],
            Kind::Heic => &[Kind::Png, Kind::Jpeg, Kind::Gif],
            Kind::Gif => &[Kind::Png, Kind::Jpeg, Kind::Heic],
            Kind::Docx | Kind::Xlsx | Kind::Pptx => &[Kind::Pdf],
            Kind::Pdf => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_kind_case_insensitively() {
        assert_eq!(Kind::from_path(Path::new("a/B.JPG")), Some(Kind::Jpeg));
        assert_eq!(Kind::from_path(Path::new("x.tiff")), None);
    }

    #[test]
    fn never_offers_own_kind() {
        for k in [Kind::Png, Kind::Jpeg, Kind::Heic, Kind::Gif, Kind::Docx, Kind::Xlsx, Kind::Pptx, Kind::Pdf] {
            assert!(!k.targets().contains(&k));
        }
    }

    #[test]
    fn documents_only_offer_pdf() {
        assert_eq!(Kind::Pptx.targets(), &[Kind::Pdf]);
        assert!(Kind::Pdf.targets().is_empty());
    }
}
