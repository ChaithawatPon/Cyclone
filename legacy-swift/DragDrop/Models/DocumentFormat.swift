import AppKit

/// Office document families, used to decide which targets make sense for a given input.
enum DocumentKind {
    case text          // doc, docx, odt
    case spreadsheet   // xls, xlsx, ods
    case presentation  // ppt, pptx, odp
    case pdf
}

/// Supported target document formats for the radial conversion wheel (converted via LibreOffice `soffice`).
enum DocumentFormat: String, CaseIterable {
    case docx
    case xlsx
    case pptx
    case pdf
    case odt
    case ods
    case odp

    var displayName: String {
        switch self {
        case .docx: return "DOCX"
        case .xlsx: return "XLSX"
        case .pptx: return "PPTX"
        case .pdf:  return "PDF"
        case .odt:  return "ODT"
        case .ods:  return "ODS"
        case .odp:  return "ODP"
        }
    }

    var subtitle: String {
        switch self {
        case .docx: return "Word Document (.docx)"
        case .xlsx: return "Excel Workbook (.xlsx)"
        case .pptx: return "PowerPoint Deck (.pptx)"
        case .pdf:  return "Portable Document (.pdf)"
        case .odt:  return "OpenDocument Text (.odt)"
        case .ods:  return "OpenDocument Sheet (.ods)"
        case .odp:  return "OpenDocument Slides (.odp)"
        }
    }

    var fileExtension: String { rawValue }

    /// Target string passed to `soffice --convert-to`.
    var sofficeTarget: String { rawValue }

    var accentColor: NSColor {
        switch self {
        case .docx: return NSColor(calibratedRed: 0.24, green: 0.50, blue: 0.98, alpha: 1.0) // Word blue
        case .xlsx: return NSColor(calibratedRed: 0.22, green: 0.72, blue: 0.40, alpha: 1.0) // Excel green
        case .pptx: return NSColor(calibratedRed: 0.96, green: 0.42, blue: 0.22, alpha: 1.0) // PowerPoint orange
        case .pdf:  return NSColor(calibratedRed: 0.90, green: 0.25, blue: 0.28, alpha: 1.0) // PDF red
        case .odt:  return NSColor(calibratedRed: 0.40, green: 0.62, blue: 0.92, alpha: 1.0)
        case .ods:  return NSColor(calibratedRed: 0.45, green: 0.78, blue: 0.55, alpha: 1.0)
        case .odp:  return NSColor(calibratedRed: 0.98, green: 0.65, blue: 0.30, alpha: 1.0)
        }
    }

    /// Recognized input extensions routed to the document wheel.
    static let supportedInputExtensions: Set<String> = [
        "doc", "docx", "odt", "xls", "xlsx", "ods", "ppt", "pptx", "odp", "pdf"
    ]

    static func isSupportedDocumentFile(_ url: URL) -> Bool {
        url.isFileURL && supportedInputExtensions.contains(url.pathExtension.lowercased())
    }

    /// Detects the document kind of an input file from its extension.
    static func kind(of url: URL) -> DocumentKind? {
        switch url.pathExtension.lowercased() {
        case "doc", "docx", "odt": return .text
        case "xls", "xlsx", "ods": return .spreadsheet
        case "ppt", "pptx", "odp": return .presentation
        case "pdf":                return .pdf
        default:                   return nil
        }
    }

    /// Wheel targets that make sense for a given input kind.
    static func targets(for kind: DocumentKind) -> [DocumentFormat] {
        switch kind {
        case .text:         return [.docx, .odt, .pdf]
        case .spreadsheet:  return [.xlsx, .ods, .pdf]
        case .presentation: return [.pptx, .odp, .pdf]
        case .pdf:          return [.docx] // best-effort fallback
        }
    }
}
