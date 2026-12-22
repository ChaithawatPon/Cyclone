//! File kinds Cyclone understands and which targets each one offers on the wheel.

use crate::tools::Tools;
use std::path::{Path, PathBuf};

/// Most slices the wheel shows. More would be too small to hit.
pub const MAX_SLICES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
    Docx,
    Xlsx,
    Pptx,
    Odt,
    Odp,
    Pdf,
    Txt,
    Rtf,
    Html,
    Md,
    Csv,
    Json,
    Mp3,
    M4a,
    Wav,
    Mp4,
    Mov,
    /// Not a file type: the "remove the background" slice on a picture. It writes a PNG.
    Cutout,
    /// Not a file type: sends the dragged files by AirDrop. It converts nothing.
    AirDrop,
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
            "odt" => Kind::Odt,
            "odp" => Kind::Odp,
            "pdf" => Kind::Pdf,
            "txt" => Kind::Txt,
            "rtf" => Kind::Rtf,
            "html" | "htm" => Kind::Html,
            "md" | "markdown" => Kind::Md,
            "csv" => Kind::Csv,
            "json" => Kind::Json,
            "mp3" => Kind::Mp3,
            "m4a" => Kind::M4a,
            "wav" => Kind::Wav,
            "mp4" => Kind::Mp4,
            "mov" => Kind::Mov,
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
            Kind::Odt => "odt",
            Kind::Odp => "odp",
            Kind::Pdf => "pdf",
            Kind::Txt => "txt",
            Kind::Rtf => "rtf",
            Kind::Html => "html",
            Kind::Md => "md",
            Kind::Csv => "csv",
            Kind::Json => "json",
            Kind::Mp3 => "mp3",
            Kind::M4a => "m4a",
            Kind::Wav => "wav",
            Kind::Mp4 => "mp4",
            Kind::Mov => "mov",
            Kind::Cutout => "png",
            Kind::AirDrop => "",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Png => "PNG",
            Kind::Jpeg => "JPEG",
            Kind::Docx => "DOCX",
            Kind::Xlsx => "XLSX",
            Kind::Pptx => "PPTX",
            Kind::Odt => "ODT",
            Kind::Odp => "ODP",
            Kind::Pdf => "PDF",
            Kind::Txt => "TXT",
            Kind::Rtf => "RTF",
            Kind::Html => "HTML",
            Kind::Md => "MD",
            Kind::Csv => "CSV",
            Kind::Json => "JSON",
            Kind::Mp3 => "MP3",
            Kind::M4a => "M4A",
            Kind::Wav => "WAV",
            Kind::Mp4 => "MP4",
            Kind::Mov => "MOV",
            Kind::Cutout => "CUTOUT",
            Kind::AirDrop => "AIRDROP",
        }
    }

    /// Fixed slice colour, as a hue in degrees. A table, not a hash of the label, so no two kinds
    /// share a colour and reordering the enum never changes one.
    pub fn hue(self) -> u32 {
        match self {
            Kind::Pdf => 0,
            Kind::Pptx => 17,
            Kind::Odp => 34,
            Kind::Html => 51,
            Kind::Json => 68,
            Kind::Csv => 85,
            Kind::Xlsx => 102,
            Kind::M4a => 119,
            Kind::Mp3 => 136,
            Kind::Png => 153,
            Kind::Jpeg => 170,
            Kind::Docx => 187,
            Kind::Odt => 204,
            Kind::Rtf => 221,
            Kind::Txt => 238,
            Kind::Md => 255,
            Kind::Mp4 => 272,
            Kind::Mov => 289,
            Kind::Wav => 306,
            Kind::Cutout => 323,
            Kind::AirDrop => 340,
        }
    }

    /// Video containers: converting one to audio drops the picture.
    pub fn is_video(self) -> bool {
        matches!(self, Kind::Mp4 | Kind::Mov)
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
    /// Never its own kind, never more than `MAX_SLICES`. A slice that needs an optional tool
    /// appears only when that tool was found.
    pub fn targets(self, tools: Tools) -> Vec<Kind> {
        let (office, pandoc, ffmpeg) = (tools.libreoffice, tools.pandoc, tools.ffmpeg);
        // Document-to-PDF is done by LibreOffice, so the PDF slice needs it. Images use sips and always have it.
        let pdf: &[Kind] = if office { &[Kind::Pdf] } else { &[] };
        let mut all = match self {
            Kind::Png => vec![Kind::Jpeg, Kind::Pdf],
            Kind::Jpeg => vec![Kind::Png, Kind::Pdf],
            Kind::Docx => [pdf, &[Kind::Rtf, Kind::Txt, Kind::Html]].concat(),
            Kind::Xlsx | Kind::Pptx => pdf.to_vec(),
            Kind::Pdf => vec![Kind::Txt, Kind::Docx, Kind::Jpeg, Kind::Png],
            Kind::Txt => [&[Kind::Rtf, Kind::Html, Kind::Docx][..], pdf].concat(),
            Kind::Rtf => [&[Kind::Txt, Kind::Html, Kind::Docx][..], pdf].concat(),
            Kind::Html => [&[Kind::Txt, Kind::Rtf, Kind::Docx][..], pdf].concat(),
            Kind::Csv => vec![Kind::Json],
            Kind::Json => vec![Kind::Csv],
            Kind::Odt if office => vec![Kind::Pdf, Kind::Docx],
            Kind::Odp if office => vec![Kind::Pdf, Kind::Pptx],
            Kind::Md if pandoc => [&[Kind::Docx, Kind::Html, Kind::Txt][..], pdf].concat(),
            Kind::Mp3 if ffmpeg => vec![Kind::M4a, Kind::Wav],
            Kind::M4a if ffmpeg => vec![Kind::Mp3, Kind::Wav],
            Kind::Wav if ffmpeg => vec![Kind::Mp3, Kind::M4a],
            Kind::Mp4 if ffmpeg => vec![Kind::Mp3, Kind::Mov],
            Kind::Mov if ffmpeg => vec![Kind::Mp4, Kind::Mp3],
            _ => vec![],
        };
        // Slices that need an optional tool, added after the always-available ones.
        let extra: &[(bool, Kind)] = match self {
            Kind::Docx => &[(office, Kind::Odt), (pandoc, Kind::Md)],
            Kind::Xlsx => &[(office, Kind::Csv)],
            Kind::Pptx => &[(office, Kind::Odp)],
            Kind::Pdf => &[(office, Kind::Pptx)],
            Kind::Png | Kind::Jpeg => &[(tools.cutout, Kind::Cutout)],
            Kind::Html => &[(pandoc, Kind::Md)],
            Kind::Csv => &[(office, Kind::Xlsx)],
            _ => &[],
        };
        all.extend(extra.iter().filter(|(on, _)| *on).map(|(_, k)| *k));
        all.truncate(MAX_SLICES);
        all
    }
}

/// Slices that fit every dragged file, in the order of the first file's slices. A multi-file drop shows only
/// these, so each file converts. Empty when there are no files or nothing is shared.
pub fn common_targets(kinds: &[Kind], tools: Tools) -> Vec<Kind> {
    let Some((first, rest)) = kinds.split_first() else { return Vec::new() };
    let mut out = first.targets(tools);
    for k in rest {
        let other = k.targets(tools);
        out.retain(|t| other.contains(t));
    }
    out
}

/// Every slice the Wheel shows for a drag: the shared conversions, then AirDrop last. AirDrop is offered for
/// any non-empty drag, even one Cyclone cannot convert. Conversions are cut to make room; AirDrop never is.
pub fn wheel_slices(files: &[PathBuf], tools: Tools) -> Vec<Kind> {
    if files.is_empty() {
        return Vec::new();
    }
    let kinds: Vec<Kind> = files.iter().filter_map(|f| Kind::from_path(f)).collect();
    let mut out = common_targets(&kinds, tools);
    out.truncate(MAX_SLICES - 1);
    out.push(Kind::AirDrop);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Kind; 21] = [
        Kind::Png,
        Kind::Jpeg,
        Kind::Docx,
        Kind::Xlsx,
        Kind::Pptx,
        Kind::Odt,
        Kind::Odp,
        Kind::Pdf,
        Kind::Txt,
        Kind::Rtf,
        Kind::Html,
        Kind::Md,
        Kind::Csv,
        Kind::Json,
        Kind::Mp3,
        Kind::M4a,
        Kind::Wav,
        Kind::Mp4,
        Kind::Mov,
        Kind::Cutout,
        Kind::AirDrop,
    ];
    const EVERYTHING: Tools = Tools { libreoffice: true, ffmpeg: true, pandoc: true, cutout: true };

    #[test]
    fn detects_kind_case_insensitively() {
        assert_eq!(Kind::from_path(Path::new("a/B.JPG")), Some(Kind::Jpeg));
        assert_eq!(Kind::from_path(Path::new("x.tiff")), None);
    }

    #[test]
    fn every_kind_has_its_own_colour() {
        let hues: Vec<u32> = ALL.iter().map(|k| k.hue()).collect();
        for (i, a) in hues.iter().enumerate() {
            assert!(*a < 360);
            for b in &hues[i + 1..] {
                let d = a.abs_diff(*b);
                assert!(d.min(360 - d) >= 15, "hues {a} and {b} too close");
            }
        }
    }

    #[test]
    fn pictures_offer_cutout_only_when_macos_has_it() {
        let on = Tools { cutout: true, ..Tools::default() };
        assert_eq!(Kind::Png.targets(on), vec![Kind::Jpeg, Kind::Pdf, Kind::Cutout]);
        assert_eq!(Kind::Jpeg.targets(on), vec![Kind::Png, Kind::Pdf, Kind::Cutout]);
        assert!(!Kind::Png.targets(Tools::default()).contains(&Kind::Cutout));
        // Cutout is a slice, never a file type, and nothing else offers it.
        assert!(Kind::Cutout.targets(on).is_empty());
        assert!(Kind::Pdf.targets(on).iter().all(|k| *k != Kind::Cutout));
    }

    #[test]
    fn gif_and_heic_are_gone() {
        assert_eq!(Kind::from_path(Path::new("a.gif")), None);
        assert_eq!(Kind::from_path(Path::new("a.heic")), None);
    }

    #[test]
    fn never_offers_own_kind_and_stays_capped() {
        for tools in [Tools::default(), EVERYTHING] {
            for k in ALL {
                let t = k.targets(tools);
                assert!(!t.contains(&k), "{k:?} offers itself");
                assert!(t.len() <= MAX_SLICES);
            }
        }
    }

    #[test]
    fn images_offer_the_other_image_and_pdf() {
        assert_eq!(Kind::Png.targets(Tools::default()), vec![Kind::Jpeg, Kind::Pdf]);
        assert_eq!(Kind::Jpeg.targets(Tools::default()), vec![Kind::Png, Kind::Pdf]);
    }

    #[test]
    fn text_kinds_offer_each_other_and_pdf() {
        assert_eq!(Kind::Txt.targets(Tools::default()), vec![Kind::Rtf, Kind::Html, Kind::Docx]);
        let office = Tools { libreoffice: true, ..Tools::default() };
        assert_eq!(Kind::Txt.targets(office), vec![Kind::Rtf, Kind::Html, Kind::Docx, Kind::Pdf]);
        assert_eq!(Kind::Csv.targets(Tools::default()), vec![Kind::Json]);
        assert_eq!(Kind::Json.targets(Tools::default()), vec![Kind::Csv]);
    }

    #[test]
    fn documents_need_libreoffice_for_pdf() {
        let office = Tools { libreoffice: true, ..Tools::default() };
        assert!(Kind::Pptx.targets(Tools::default()).is_empty());
        assert_eq!(Kind::Pptx.targets(office), vec![Kind::Pdf, Kind::Odp]);
        assert_eq!(Kind::Docx.targets(Tools::default()), vec![Kind::Rtf, Kind::Txt, Kind::Html]);
        assert_eq!(Kind::Docx.targets(office)[0], Kind::Pdf);
        assert_eq!(Kind::Pdf.targets(Tools::default()), vec![Kind::Txt, Kind::Docx, Kind::Jpeg, Kind::Png]);
    }

    #[test]
    fn slices_that_need_a_tool_are_hidden_without_it() {
        for k in [Kind::Odt, Kind::Odp, Kind::Md, Kind::Mp3, Kind::M4a, Kind::Wav, Kind::Mp4, Kind::Mov] {
            assert!(k.targets(Tools::default()).is_empty(), "{k:?} should have no slices without its tool");
        }
        assert!(!Kind::Docx.targets(Tools::default()).contains(&Kind::Odt));
        assert!(!Kind::Docx.targets(Tools::default()).contains(&Kind::Md));
        assert!(!Kind::Xlsx.targets(Tools::default()).contains(&Kind::Csv));
    }

    #[test]
    fn slices_appear_when_their_tool_is_found() {
        assert_eq!(Kind::Pdf.targets(Tools::default()), vec![Kind::Txt, Kind::Docx, Kind::Jpeg, Kind::Png]);
        assert_eq!(Kind::Pdf.targets(Tools { libreoffice: true, ..Tools::default() }), vec![Kind::Txt, Kind::Docx, Kind::Jpeg, Kind::Png, Kind::Pptx]);
        assert_eq!(Kind::Xlsx.targets(EVERYTHING), vec![Kind::Pdf, Kind::Csv]);
        assert_eq!(Kind::Wav.targets(Tools { ffmpeg: true, ..Tools::default() }), vec![Kind::Mp3, Kind::M4a]);
        assert!(!Kind::Md.targets(Tools { pandoc: true, ..Tools::default() }).contains(&Kind::Pdf));
        assert!(Kind::Md.targets(EVERYTHING).contains(&Kind::Pdf));
        assert!(Kind::Mp4.targets(Tools { ffmpeg: true, ..Tools::default() }).contains(&Kind::Mp3));
    }

    #[test]
    fn wheel_slices_add_airdrop_last_to_any_drag() {
        let t = Tools::default();
        assert_eq!(wheel_slices(&[PathBuf::from("a.xyz")], t), vec![Kind::AirDrop]);
        assert_eq!(wheel_slices(&[PathBuf::from("a.png")], t), vec![Kind::Jpeg, Kind::Pdf, Kind::AirDrop]);
        assert_eq!(wheel_slices(&[PathBuf::from("a.png"), PathBuf::from("b.csv")], t), vec![Kind::AirDrop]);
        assert!(wheel_slices(&[], t).is_empty());
    }

    #[test]
    fn wheel_slices_cap_cuts_conversions_never_airdrop() {
        for k in ALL {
            let files = [PathBuf::from(format!("a.{}", k.extension()))];
            for tools in [Tools::default(), EVERYTHING] {
                let s = wheel_slices(&files, tools);
                assert!(s.len() <= MAX_SLICES, "{k:?} gives {} slices", s.len());
                assert_eq!(s.last(), Some(&Kind::AirDrop));
            }
        }
    }

    #[test]
    fn multi_file_drop_offers_only_shared_slices() {
        let t = Tools::default();
        assert_eq!(common_targets(&[Kind::Png, Kind::Png], t), vec![Kind::Jpeg, Kind::Pdf]);
        assert_eq!(common_targets(&[Kind::Png, Kind::Jpeg], t), vec![Kind::Pdf]);
        assert_eq!(common_targets(&[Kind::Txt, Kind::Docx], t), vec![Kind::Rtf, Kind::Html]);
        assert!(common_targets(&[Kind::Png, Kind::Csv], t).is_empty());
        assert!(common_targets(&[], t).is_empty());
    }
}
