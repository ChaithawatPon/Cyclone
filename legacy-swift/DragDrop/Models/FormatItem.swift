import AppKit

/// Common shape for anything that can be shown as a wedge in the radial wheel.
protocol FormatItem {
    var identifier: String { get }
    var displayName: String { get }
    var subtitle: String { get }
    var fileExtension: String { get }
    var accentColor: NSColor { get }
}

/// Which conversion family a wheel item belongs to (used to route a drop to the right service).
enum FormatSource: Equatable {
    case image(ImageFormat)
    case document(DocumentFormat)
}

/// Type-erased wheel item so `RadialWheelView` can render image and document formats alike.
struct WheelItem: FormatItem, Equatable {
    let identifier: String
    let displayName: String
    let subtitle: String
    let fileExtension: String
    let accentColor: NSColor
    let source: FormatSource

    init(_ format: ImageFormat) {
        identifier = "image:\(format.rawValue)"
        displayName = format.displayName
        subtitle = format.subtitle
        fileExtension = format.fileExtension
        accentColor = format.accentColor
        source = .image(format)
    }

    init(_ format: DocumentFormat) {
        identifier = "document:\(format.rawValue)"
        displayName = format.displayName
        subtitle = format.subtitle
        fileExtension = format.fileExtension
        accentColor = format.accentColor
        source = .document(format)
    }

    static func == (lhs: WheelItem, rhs: WheelItem) -> Bool {
        lhs.identifier == rhs.identifier
    }
}
