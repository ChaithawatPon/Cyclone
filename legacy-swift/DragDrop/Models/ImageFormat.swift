import AppKit

/// Supported target image formats for the radial conversion wheel.
enum ImageFormat: String, CaseIterable {
    case png
    case jpeg
    case heic
    case tiff
    case gif
    case bmp

    /// User-facing uppercase badge label shown in the radial wheel.
    var displayName: String {
        switch self {
        case .png:  return "PNG"
        case .jpeg: return "JPEG"
        case .heic: return "HEIC"
        case .tiff: return "TIFF"
        case .gif:  return "GIF"
        case .bmp:  return "BMP"
        }
    }

    /// Subtitle description shown when hovering a format wedge.
    var subtitle: String {
        switch self {
        case .png:  return "Lossless & Transparency"
        case .jpeg: return "Compressed Photo (.jpg)"
        case .heic: return "High Efficiency (.heic)"
        case .tiff: return "Archival Raster (.tiff)"
        case .gif:  return "Graphics Interchange (.gif)"
        case .bmp:  return "Uncompressed Bitmap (.bmp)"
        }
    }

    /// Format identifier passed to `sips -s format <sipsFormatName>`.
    var sipsFormatName: String {
        switch self {
        case .png:  return "png"
        case .jpeg: return "jpeg"
        case .heic: return "heic"
        case .tiff: return "tiff"
        case .gif:  return "gif"
        case .bmp:  return "bmp"
        }
    }

    /// Output file extension used when saving converted images.
    var fileExtension: String {
        switch self {
        case .png:  return "png"
        case .jpeg: return "jpg"
        case .heic: return "heic"
        case .tiff: return "tiff"
        case .gif:  return "gif"
        case .bmp:  return "bmp"
        }
    }

    /// Accent color for highlighting each wedge in the radial wheel.
    var accentColor: NSColor {
        switch self {
        case .png:  return NSColor(calibratedRed: 1.00, green: 0.55, blue: 0.16, alpha: 1.0) // DragDrop orange
        case .jpeg: return NSColor(calibratedRed: 0.96, green: 0.37, blue: 0.24, alpha: 1.0) // Coral red-orange
        case .heic: return NSColor(calibratedRed: 0.24, green: 0.62, blue: 0.98, alpha: 1.0) // Sky blue
        case .tiff: return NSColor(calibratedRed: 0.62, green: 0.44, blue: 0.96, alpha: 1.0) // Iris purple
        case .gif:  return NSColor(calibratedRed: 0.22, green: 0.78, blue: 0.54, alpha: 1.0) // Emerald green
        case .bmp:  return NSColor(calibratedRed: 0.98, green: 0.74, blue: 0.20, alpha: 1.0) // Amber gold
        }
    }

    /// Recognized source image file extensions that `sips` can read.
    static let supportedInputExtensions: Set<String> = [
        "png", "jpg", "jpeg", "heic", "heif", "tif", "tiff", "gif", "bmp",
        "webp", "avif", "jp2", "psd", "tga", "exr", "ico", "icns", "dng",
        "cr2", "cr3", "nef", "arw", "orf", "rw2", "raf"
    ]

    /// Returns true if the given file URL points to a recognizable image file.
    static func isSupportedImageFile(_ url: URL) -> Bool {
        guard url.isFileURL else { return false }
        let ext = url.pathExtension.lowercased()
        if supportedInputExtensions.contains(ext) {
            return true
        }
        if let resourceValues = try? url.resourceValues(forKeys: [.contentTypeKey]),
           let contentType = resourceValues.contentType {
            return contentType.conforms(to: .image)
        }
        return false
    }
}
