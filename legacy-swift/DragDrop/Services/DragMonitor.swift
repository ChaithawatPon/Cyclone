import AppKit

protocol DragMonitorDelegate: AnyObject {
    func dragMonitor(_ monitor: DragMonitor, didActivateWithShiftAt screenPoint: NSPoint, draggedURLs: [URL])
    func dragMonitor(_ monitor: DragMonitor, didUpdateDragLocation screenPoint: NSPoint)
    func dragMonitor(_ monitor: DragMonitor, didDeactivateShiftDuringDragAt screenPoint: NSPoint)
    func dragMonitor(_ monitor: DragMonitor, didEndDragAt screenPoint: NSPoint, draggedURLs: [URL])
}

/// Monitors global mouse and modifier key events to detect when Shift is held during an active Finder drag.
final class DragMonitor {
    weak var delegate: DragMonitorDelegate?

    private var globalMonitor: Any?
    private var localMonitor: Any?

    private let dragPasteboard = NSPasteboard(name: .drag)
    private var baselineDragChangeCount: Int = 0
    private var isLeftMouseDown: Bool = false
    private var isDragging: Bool = false
    private var isShiftOverlayActive: Bool = false
    private var mouseDownLocation: NSPoint = .zero
    private var cachedDraggedURLs: [URL] = []

    /// Minimum cursor movement (in points) required to treat mouse-down motion as a drag.
    private let dragDistanceThreshold: CGFloat = 4.0

    var isRunning: Bool {
        globalMonitor != nil
    }

    init() {
        baselineDragChangeCount = dragPasteboard.changeCount
    }

    deinit {
        stop()
    }

    /// Starts global and local event monitoring for mouse drags and Shift modifier changes.
    func start() {
        guard globalMonitor == nil else { return }

        baselineDragChangeCount = dragPasteboard.changeCount
        let eventMask: NSEvent.EventTypeMask = [
            .leftMouseDown,
            .leftMouseDragged,
            .leftMouseUp,
            .flagsChanged
        ]

        globalMonitor = NSEvent.addGlobalMonitorForEvents(matching: eventMask) { [weak self] event in
            self?.handleEvent(event)
        }

        localMonitor = NSEvent.addLocalMonitorForEvents(matching: eventMask) { [weak self] event in
            self?.handleEvent(event)
            return event
        }
    }

    /// Stops all active event monitors.
    func stop() {
        if let globalMonitor = globalMonitor {
            NSEvent.removeMonitor(globalMonitor)
            self.globalMonitor = nil
        }
        if let localMonitor = localMonitor {
            NSEvent.removeMonitor(localMonitor)
            self.localMonitor = nil
        }
        resetDragSessionState()
    }

    // MARK: - Event Processing

    private func handleEvent(_ event: NSEvent) {
        let currentMouseLocation = NSEvent.mouseLocation

        switch event.type {
        case .leftMouseDown:
            isLeftMouseDown = true
            isDragging = false
            isShiftOverlayActive = false
            mouseDownLocation = currentMouseLocation
            cachedDraggedURLs = []
            baselineDragChangeCount = dragPasteboard.changeCount

        case .leftMouseDragged:
            if !isLeftMouseDown {
                isLeftMouseDown = true
                mouseDownLocation = currentMouseLocation
            }

            let distance = hypot(
                currentMouseLocation.x - mouseDownLocation.x,
                currentMouseLocation.y - mouseDownLocation.y
            )
            if distance >= dragDistanceThreshold {
                isDragging = true
            }

            guard isDragging else { return }

            refreshDraggedURLsIfNeeded()

            let isShiftPressed = event.modifierFlags.contains(.shift)
            if isShiftPressed {
                if !isShiftOverlayActive {
                    tryActivateShiftOverlay(at: currentMouseLocation)
                } else {
                    delegate?.dragMonitor(self, didUpdateDragLocation: currentMouseLocation)
                }
            } else if isShiftOverlayActive {
                isShiftOverlayActive = false
                delegate?.dragMonitor(self, didDeactivateShiftDuringDragAt: currentMouseLocation)
            }

        case .flagsChanged:
            let leftButtonStillPressed = (NSEvent.pressedMouseButtons & 1) != 0
            if !leftButtonStillPressed {
                if isShiftOverlayActive {
                    isShiftOverlayActive = false
                    delegate?.dragMonitor(self, didDeactivateShiftDuringDragAt: currentMouseLocation)
                }
                resetDragSessionState()
                return
            }

            guard isDragging else { return }
            refreshDraggedURLsIfNeeded()

            let isShiftPressed = event.modifierFlags.contains(.shift)
            if isShiftPressed && !isShiftOverlayActive {
                tryActivateShiftOverlay(at: currentMouseLocation)
            } else if !isShiftPressed && isShiftOverlayActive {
                isShiftOverlayActive = false
                delegate?.dragMonitor(self, didDeactivateShiftDuringDragAt: currentMouseLocation)
            }

        case .leftMouseUp:
            let wasOverlayActive = isShiftOverlayActive
            let urls = cachedDraggedURLs.isEmpty ? currentDragPasteboardFileURLs() : cachedDraggedURLs
            resetDragSessionState()

            if wasOverlayActive {
                delegate?.dragMonitor(self, didEndDragAt: currentMouseLocation, draggedURLs: urls)
            }

        default:
            break
        }
    }

    private func tryActivateShiftOverlay(at screenPoint: NSPoint) {
        guard isActiveFinderOrFileDrag() else { return }
        isShiftOverlayActive = true
        delegate?.dragMonitor(self, didActivateWithShiftAt: screenPoint, draggedURLs: cachedDraggedURLs)
    }

    /// Checks whether the current drag operation involves Finder or file URLs on the drag pasteboard.
    private func isActiveFinderOrFileDrag() -> Bool {
        refreshDraggedURLsIfNeeded()

        if !cachedDraggedURLs.isEmpty {
            return true
        }

        // Check if Finder is the frontmost application performing a drag
        if let frontmostBundleID = NSWorkspace.shared.frontmostApplication?.bundleIdentifier,
           frontmostBundleID == "com.apple.finder" {
            let urls = currentDragPasteboardFileURLs()
            if !urls.isEmpty {
                cachedDraggedURLs = urls
            }
            return true
        }

        return false
    }

    private func refreshDraggedURLsIfNeeded() {
        let currentChangeCount = dragPasteboard.changeCount
        if currentChangeCount != baselineDragChangeCount || cachedDraggedURLs.isEmpty {
            let urls = currentDragPasteboardFileURLs()
            if !urls.isEmpty {
                cachedDraggedURLs = urls
            }
        }
    }

    private func currentDragPasteboardFileURLs() -> [URL] {
        let urls = RadialWheelView.extractFileURLs(from: dragPasteboard)
        let imageURLs = urls.filter { ImageFormat.isSupportedImageFile($0) }
        if !imageURLs.isEmpty { return imageURLs }
        let documentURLs = urls.filter { DocumentFormat.isSupportedDocumentFile($0) }
        return !documentURLs.isEmpty ? documentURLs : urls
    }

    private func resetDragSessionState() {
        isLeftMouseDown = false
        isDragging = false
        isShiftOverlayActive = false
        cachedDraggedURLs = []
        baselineDragChangeCount = dragPasteboard.changeCount
    }
}
