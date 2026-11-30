import AppKit

protocol RadialWheelViewDelegate: AnyObject {
    func radialWheelView(_ view: RadialWheelView, didHoverFormat format: WheelItem?)
    func radialWheelView(_ view: RadialWheelView, didDropFileURLs urls: [URL], onto format: WheelItem)
    func radialWheelViewDidCancelDrop(_ view: RadialWheelView)
}

/// Custom AppKit view that renders a 6-slice radial format selector wheel and accepts file drops.
final class RadialWheelView: NSView {
    weak var delegate: RadialWheelViewDelegate?

    /// Wedges currently displayed; swapped per drag session (image vs. document formats).
    var formats: [WheelItem] = ImageFormat.allCases.map { WheelItem($0) } {
        didSet {
            hoveredFormat = nil
            needsDisplay = true
        }
    }

    /// Currently highlighted format slice when the cursor is within the active ring.
    private(set) var hoveredFormat: WheelItem? {
        didSet {
            if oldValue != hoveredFormat {
                NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .default)
                delegate?.radialWheelView(self, didHoverFormat: hoveredFormat)
                needsDisplay = true
            }
        }
    }

    /// Summary label of the currently dragged file(s), shown in the center hub.
    var draggedItemSummary: String = "Drop Image" {
        didSet {
            needsDisplay = true
        }
    }

    // Geometry constants
    private let innerRadius: CGFloat = 52.0
    private let outerRadius: CGFloat = 132.0
    private let hoveredOuterRadius: CGFloat = 140.0
    private let sliceGapRadians: CGFloat = 0.035

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        commonInit()
    }

    required init?(coder: NSCoder) {
        super.init(coder: coder)
        commonInit()
    }

    private func commonInit() {
        wantsLayer = true
        layer?.backgroundColor = NSColor.clear.cgColor
        registerForDraggedTypes([.fileURL])
    }

    // MARK: - Cursor & Hit Geometry

    /// Updates the hovered wedge based on a point in screen coordinates.
    func updateHoverWithScreenPoint(_ screenPoint: NSPoint) {
        guard let window = self.window else { return }
        let windowPoint = window.convertPoint(fromScreen: screenPoint)
        let viewPoint = convert(windowPoint, from: nil)
        hoveredFormat = formatAtPoint(viewPoint)
    }

    /// Resets the hovered slice state.
    func resetHover() {
        hoveredFormat = nil
    }

    /// Determines which format wedge (if any) contains the given view-coordinate point.
    func formatAtPoint(_ point: NSPoint) -> WheelItem? {
        let center = NSPoint(x: bounds.midX, y: bounds.midY)
        let dx = point.x - center.x
        let dy = point.y - center.y
        let distance = hypot(dx, dy)

        // Dead zone inside hub or outside wheel ring (allow generous outer drop tolerance)
        guard distance >= innerRadius && distance <= (hoveredOuterRadius + 24.0) else {
            return nil
        }

        // Measure angle clockwise starting from top (12 o'clock = 0 radians)
        var angleFromTop = atan2(dx, dy)
        if angleFromTop < 0 {
            angleFromTop += 2.0 * .pi
        }

        let sliceAngle = (2.0 * CGFloat.pi) / CGFloat(formats.count)
        // Offset by half a slice so the first slice (PNG) is centered at 12 o'clock
        let shiftedAngle = (angleFromTop + sliceAngle / 2.0).truncatingRemainder(dividingBy: 2.0 * CGFloat.pi)
        let index = Int(shiftedAngle / sliceAngle) % formats.count
        return formats[index]
    }

    // MARK: - Drawing

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)

        guard let context = NSGraphicsContext.current?.cgContext else { return }
        context.saveGState()
        defer { context.restoreGState() }

        let center = NSPoint(x: bounds.midX, y: bounds.midY)
        let count = formats.count
        let sliceAngle = (2.0 * CGFloat.pi) / CGFloat(count)

        // Subtle outer ambient glow ring
        let backdropPath = NSBezierPath(
            ovalIn: NSRect(
                x: center.x - outerRadius - 6,
                y: center.y - outerRadius - 6,
                width: (outerRadius + 6) * 2,
                height: (outerRadius + 6) * 2
            )
        )
        NSColor(calibratedWhite: 0.06, alpha: 0.55).setFill()
        backdropPath.fill()

        // Draw each radial sector
        for (index, format) in formats.enumerated() {
            let isHovered = (format == hoveredFormat)
            // Clockwise from 12 o'clock in standard AppKit coordinates (0 rad = 3 o'clock, pi/2 = 12 o'clock)
            let centerAngle = (CGFloat.pi / 2.0) - CGFloat(index) * sliceAngle
            let startAngle = centerAngle + (sliceAngle / 2.0) - sliceGapRadians
            let endAngle = centerAngle - (sliceAngle / 2.0) + sliceGapRadians

            let currentInner = isHovered ? innerRadius - 2.0 : innerRadius
            let currentOuter = isHovered ? hoveredOuterRadius : outerRadius

            let wedgePath = makeWedgePath(
                center: center,
                innerRadius: currentInner,
                outerRadius: currentOuter,
                startAngle: startAngle,
                endAngle: endAngle
            )

            if isHovered {
                format.accentColor.withAlphaComponent(0.95).setFill()
                wedgePath.fill()

                NSColor.white.withAlphaComponent(0.85).setStroke()
                wedgePath.lineWidth = 2.0
                wedgePath.stroke()
            } else {
                NSColor(calibratedRed: 0.14, green: 0.15, blue: 0.18, alpha: 0.92).setFill()
                wedgePath.fill()

                format.accentColor.withAlphaComponent(0.45).setStroke()
                wedgePath.lineWidth = 1.25
                wedgePath.stroke()
            }

            // Draw format label and color dot inside the wedge
            let labelRadius = (currentInner + currentOuter) * 0.5
            let labelCenter = NSPoint(
                x: center.x + cos(centerAngle) * labelRadius,
                y: center.y + sin(centerAngle) * labelRadius
            )
            drawFormatLabel(for: format, at: labelCenter, isHovered: isHovered)
        }

        // Draw center hub
        drawCenterHub(at: center)
    }

    private func makeWedgePath(
        center: NSPoint,
        innerRadius: CGFloat,
        outerRadius: CGFloat,
        startAngle: CGFloat,
        endAngle: CGFloat
    ) -> NSBezierPath {
        let path = NSBezierPath()
        let startDegrees = startAngle * 180.0 / .pi
        let endDegrees = endAngle * 180.0 / .pi

        path.appendArc(
            withCenter: center,
            radius: outerRadius,
            startAngle: startDegrees,
            endAngle: endDegrees,
            clockwise: true
        )
        path.appendArc(
            withCenter: center,
            radius: innerRadius,
            startAngle: endDegrees,
            endAngle: startDegrees,
            clockwise: false
        )
        path.close()
        return path
    }

    private func drawFormatLabel(for format: WheelItem, at point: NSPoint, isHovered: Bool) {
        let titleFont = NSFont.systemFont(ofSize: isHovered ? 15.0 : 13.5, weight: .bold)
        let titleColor = isHovered ? NSColor.white : NSColor(calibratedWhite: 0.95, alpha: 1.0)

        let titleAttributes: [NSAttributedString.Key: Any] = [
            .font: titleFont,
            .foregroundColor: titleColor
        ]
        let titleString = NSAttributedString(string: format.displayName, attributes: titleAttributes)
        let titleSize = titleString.size()

        let extFont = NSFont.monospacedSystemFont(ofSize: 10.0, weight: .medium)
        let extColor = isHovered
            ? NSColor.white.withAlphaComponent(0.9)
            : format.accentColor.withAlphaComponent(0.95)
        let extAttributes: [NSAttributedString.Key: Any] = [
            .font: extFont,
            .foregroundColor: extColor
        ]
        let extString = NSAttributedString(string: ".\(format.fileExtension)", attributes: extAttributes)
        let extSize = extString.size()

        let totalHeight = titleSize.height + extSize.height - 2.0
        let titleOrigin = NSPoint(
            x: point.x - titleSize.width / 2.0,
            y: point.y + (totalHeight / 2.0) - titleSize.height
        )
        let extOrigin = NSPoint(
            x: point.x - extSize.width / 2.0,
            y: point.y - (totalHeight / 2.0)
        )

        titleString.draw(at: titleOrigin)
        extString.draw(at: extOrigin)
    }

    private func drawCenterHub(at center: NSPoint) {
        let hubRadius = innerRadius - 6.0
        let hubRect = NSRect(
            x: center.x - hubRadius,
            y: center.y - hubRadius,
            width: hubRadius * 2.0,
            height: hubRadius * 2.0
        )

        let hubPath = NSBezierPath(ovalIn: hubRect)
        NSColor(calibratedRed: 0.10, green: 0.11, blue: 0.13, alpha: 0.96).setFill()
        hubPath.fill()

        let borderColor = hoveredFormat?.accentColor ?? NSColor(calibratedRed: 1.0, green: 0.55, blue: 0.16, alpha: 0.8)
        borderColor.setStroke()
        hubPath.lineWidth = 2.0
        hubPath.stroke()

        let primaryText: String
        let secondaryText: String
        if let hovered = hoveredFormat {
            primaryText = hovered.displayName
            secondaryText = "Drop to convert"
        } else {
            primaryText = "DragDrop"
            secondaryText = draggedItemSummary
        }

        let primaryAttributes: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 12.5, weight: .bold),
            .foregroundColor: NSColor.white
        ]
        let secondaryAttributes: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 9.5, weight: .medium),
            .foregroundColor: NSColor(calibratedWhite: 0.72, alpha: 1.0)
        ]

        let primaryAttr = NSAttributedString(string: primaryText, attributes: primaryAttributes)
        let secondaryAttr = NSAttributedString(string: secondaryText, attributes: secondaryAttributes)

        let pSize = primaryAttr.size()
        let sSize = secondaryAttr.size()

        primaryAttr.draw(
            at: NSPoint(
                x: center.x - pSize.width / 2.0,
                y: center.y + 1.0
            )
        )
        secondaryAttr.draw(
            at: NSPoint(
                x: center.x - sSize.width / 2.0,
                y: center.y - sSize.height - 1.0
            )
        )
    }

    // MARK: - NSDraggingDestination

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        let point = convert(sender.draggingLocation, from: nil)
        hoveredFormat = formatAtPoint(point)
        return .copy
    }

    override func draggingUpdated(_ sender: NSDraggingInfo) -> NSDragOperation {
        let point = convert(sender.draggingLocation, from: nil)
        hoveredFormat = formatAtPoint(point)
        return hoveredFormat != nil ? .copy : .generic
    }

    override func draggingExited(_ sender: NSDraggingInfo?) {
        hoveredFormat = nil
    }

    override func prepareForDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let point = convert(sender.draggingLocation, from: nil)
        hoveredFormat = formatAtPoint(point)
        return hoveredFormat != nil
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let point = convert(sender.draggingLocation, from: nil)
        guard let targetFormat = formatAtPoint(point) ?? hoveredFormat else {
            delegate?.radialWheelViewDidCancelDrop(self)
            return false
        }

        let pasteboard = sender.draggingPasteboard
        let urls = Self.extractFileURLs(from: pasteboard)
        guard !urls.isEmpty else {
            delegate?.radialWheelViewDidCancelDrop(self)
            return false
        }

        delegate?.radialWheelView(self, didDropFileURLs: urls, onto: targetFormat)
        return true
    }

    /// Reads file URLs from a given pasteboard (supports both single and multiple file drags).
    static func extractFileURLs(from pasteboard: NSPasteboard) -> [URL] {
        let classes: [AnyClass] = [NSURL.self]
        let options: [NSPasteboard.ReadingOptionKey: Any] = [
            .urlReadingFileURLsOnly: true
        ]
        if let urls = pasteboard.readObjects(forClasses: classes, options: options) as? [URL], !urls.isEmpty {
            return urls
        }
        return []
    }
}
