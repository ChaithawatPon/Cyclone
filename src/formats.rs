//! File kinds Cyclone understands and which targets each one offers on the wheel.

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
}

/// Optional tools found on this Mac. Empty for now; the tool detector adds fields.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tools {}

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
        }
    }

    pub fn is_image(self) -> bool {
        matches!(self, Kind::Png | Kind::Jpeg)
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
            Kind::Docx | Kind::Xlsx | Kind::Pptx => vec![Kind::Pdf],
            Kind::Pdf => vec![],
        };
        all.truncate(MAX_SLICES);
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Kind; 6] = [Kind::Png, Kind::Jpeg, Kind::Docx, Kind::Xlsx, Kind::Pptx, Kind::Pdf];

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
    fn documents_only_offer_pdf() {
        assert_eq!(Kind::Pptx.targets(Tools::default()), vec![Kind::Pdf]);
        assert!(Kind::Pdf.targets(Tools::default()).is_empty());
    }
}
