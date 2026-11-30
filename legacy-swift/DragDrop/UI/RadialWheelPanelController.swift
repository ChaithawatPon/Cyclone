import AppKit

/// Custom borderless, non-activating NSPanel that floats above Finder during a drag operation.
final class RadialOverlayPanel: NSPanel {
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

/// Controls the presentation, cursor tracking, and drop handling of the radial wheel overlay panel.
final class RadialWheelPanelController: NSObject, RadialWheelViewDelegate {
    private let panelSize = NSSize(width: 320, height: 320)
    private let panel: RadialOverlayPanel
    private let wheelView: RadialWheelView

    /// Dragged file URLs detected on the drag pasteboard for the active session.
    private var activeDraggedURLs: [URL] = []

    /// Prevents duplicate conversion if both `performDragOperation` and global `leftMouseUp` fire.
    private var hasHandledDropInCurrentSession = false

    /// Called when an image conversion completes or fails.
    var onConversionCompleted: ((Result<[URL], Error>, String) -> Void)?

    var isVisible: Bool {
        panel.isVisible
    }

    override init() {
        let initialRect = NSRect(origin: .zero, size: panelSize)
        panel = RadialOverlayPanel(
            contentRect: initialRect,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        panel.level = .popUpMenu
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.hidesOnDeactivate = false
        panel.ignoresMouseEvents = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]

        wheelView = RadialWheelView(frame: initialRect)
        panel.contentView = wheelView

        super.init()
        wheelView.delegate = self
    }

    /// Presents the radial wheel centered at `screenPoint` for the given dragged URLs.
    func show(at screenPoint: NSPoint, draggedURLs: [URL]) {
        // Route to the document wheel when the drag contains Office/PDF files (and no images).
        let hasImages = draggedURLs.contains { ImageFormat.isSupportedImageFile($0) }
        let documentURLs = draggedURLs.filter { DocumentFormat.isSupportedDocumentFile($0) }
        var summaryNoun = "images"
        var activeURLs = draggedURLs
        if !hasImages, let firstDoc = documentURLs.first, let kind = DocumentFormat.kind(of: firstDoc) {
            wheelView.formats = DocumentFormat.targets(for: kind).map { WheelItem($0) }
            // Only keep files of the same document kind, since offered targets depend on it.
            activeURLs = documentURLs.filter { DocumentFormat.kind(of: $0) == kind }
            summaryNoun = "documents"
        } else {
            wheelView.formats = ImageFormat.allCases.map { WheelItem($0) }
        }
        let draggedURLs = activeURLs
        activeDraggedURLs = draggedURLs
        hasHandledDropInCurrentSession = false

        if draggedURLs.count == 1, let first = draggedURLs.first {
            let name = first.lastPathComponent
            wheelView.draggedItemSummary = name.count > 14 ? String(name.prefix(12)) + "…" : name
        } else if draggedURLs.count > 1 {
            wheelView.draggedItemSummary = "\(draggedURLs.count) \(summaryNoun)"
        } else {
            wheelView.draggedItemSummary = summaryNoun == "images" ? "Drop Image" : "Drop Document"
        }

        wheelView.resetHover()

        let origin = NSPoint(
            x: round(screenPoint.x - panelSize.width / 2.0),
            y: round(screenPoint.y - panelSize.height / 2.0)
        )
        panel.setFrameOrigin(origin)

        if !panel.isVisible {
            panel.alphaValue = 0.0
            panel.orderFrontRegardless()
            NSAnimationContext.runAnimationGroup { context in
                context.duration = 0.12
                panel.animator().alphaValue = 1.0
            }
        } else {
            panel.orderFrontRegardless()
        }
    }

    /// Updates which slice is highlighted as the cursor moves during a drag.
    func updateCursorLocation(_ screenPoint: NSPoint) {
        guard panel.isVisible else { return }
        wheelView.updateHoverWithScreenPoint(screenPoint)
    }

    /// Handles a mouse-up drop detected by the global monitor if `NSDraggingDestination` did not already consume it.
    func handleGlobalMouseUp(at screenPoint: NSPoint, fallbackPasteboardURLs: [URL]) {
        guard panel.isVisible else { return }

        wheelView.updateHoverWithScreenPoint(screenPoint)
        guard !hasHandledDropInCurrentSession, let selectedFormat = wheelView.hoveredFormat else {
            hide()
            return
        }

        let urlsToConvert = !activeDraggedURLs.isEmpty ? activeDraggedURLs : fallbackPasteboardURLs
        guard !urlsToConvert.isEmpty else {
            hide()
            return
        }

        hasHandledDropInCurrentSession = true
        performConversion(of: urlsToConvert, to: selectedFormat)
    }

    /// Dismisses the radial wheel panel.
    func hide() {
        guard panel.isVisible else { return }
        wheelView.resetHover()
        panel.orderOut(nil)
    }

    // MARK: - RadialWheelViewDelegate

    func radialWheelView(_ view: RadialWheelView, didHoverFormat format: WheelItem?) {
        // Optional hook for status/sound updates on hover
    }

    func radialWheelView(_ view: RadialWheelView, didDropFileURLs urls: [URL], onto format: WheelItem) {
        guard !hasHandledDropInCurrentSession else { return }
        hasHandledDropInCurrentSession = true
        performConversion(of: urls, to: format)
    }

    func radialWheelViewDidCancelDrop(_ view: RadialWheelView) {
        hide()
    }

    // MARK: - Conversion Execution

    private func performConversion(of urls: [URL], to item: WheelItem) {
        hide()
        switch item.source {
        case .image(let format):
            ImageConversionService.shared.convertFiles(urls, to: format) { [weak self] result in
                self?.onConversionCompleted?(result.mapError { $0 as Error }, format.displayName)
            }
        case .document(let format):
            let docURLs = urls.filter { DocumentFormat.isSupportedDocumentFile($0) }
            DocumentConversionService.shared.convertFiles(docURLs, to: format) { [weak self] result in
                self?.onConversionCompleted?(result.mapError { $0 as Error }, format.displayName)
            }
        }
    }
}
