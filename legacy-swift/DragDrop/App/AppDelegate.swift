import AppKit

/// Application delegate coordinating the menu bar item, global drag monitor, and radial wheel overlay.
final class AppDelegate: NSObject, NSApplicationDelegate, DragMonitorDelegate {
    private var statusBarController: StatusBarController?
    private var radialWheelController: RadialWheelPanelController?
    private var dragMonitor: DragMonitor?
    private var previewDismissTimer: Timer?

    func applicationDidFinishLaunching(_ notification: Notification) {
        // Ensure background accessory mode (no Dock icon, reinforces LSUIElement=true)
        NSApp.setActivationPolicy(.accessory)

        let wheelController = RadialWheelPanelController()
        let statusController = StatusBarController()
        let monitor = DragMonitor()

        wheelController.onConversionCompleted = { [weak statusController] result, format in
            statusController?.recordConversionResult(result, format: format)
        }

        statusController.onPreviewWheelRequested = { [weak self] in
            self?.presentPreviewWheel()
        }

        monitor.delegate = self
        monitor.start()

        self.radialWheelController = wheelController
        self.statusBarController = statusController
        self.dragMonitor = monitor

        NotificationCenter.default.addObserver(
            self,
            selector: #selector(handleAccessibilityTrustChanged),
            name: AccessibilityManager.trustStateDidChangeNotification,
            object: nil
        )

        // Check Accessibility permission on launch and show the alert if not yet trusted
        DispatchQueue.main.async {
            AccessibilityManager.shared.checkAndPromptOnLaunchIfNeeded()
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        dragMonitor?.stop()
        previewDismissTimer?.invalidate()
    }

    @objc private func handleAccessibilityTrustChanged() {
        statusBarController?.updateAccessibilityStatus()
        // Restart global monitor so newly granted Accessibility permissions take effect immediately
        dragMonitor?.stop()
        dragMonitor?.start()
    }

    /// Displays the radial wheel briefly at the center of the main screen when requested from the status menu.
    private func presentPreviewWheel() {
        previewDismissTimer?.invalidate()
        let screenFrame = NSScreen.main?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        let centerPoint = NSPoint(x: screenFrame.midX, y: screenFrame.midY)
        radialWheelController?.show(at: centerPoint, draggedURLs: [])

        previewDismissTimer = Timer.scheduledTimer(withTimeInterval: 3.0, repeats: false) { [weak self] _ in
            self?.radialWheelController?.hide()
        }
    }

    // MARK: - DragMonitorDelegate

    func dragMonitor(_ monitor: DragMonitor, didActivateWithShiftAt screenPoint: NSPoint, draggedURLs: [URL]) {
        previewDismissTimer?.invalidate()
        radialWheelController?.show(at: screenPoint, draggedURLs: draggedURLs)
    }

    func dragMonitor(_ monitor: DragMonitor, didUpdateDragLocation screenPoint: NSPoint) {
        radialWheelController?.updateCursorLocation(screenPoint)
    }

    func dragMonitor(_ monitor: DragMonitor, didDeactivateShiftDuringDragAt screenPoint: NSPoint) {
        radialWheelController?.hide()
    }

    func dragMonitor(_ monitor: DragMonitor, didEndDragAt screenPoint: NSPoint, draggedURLs: [URL]) {
        radialWheelController?.handleGlobalMouseUp(at: screenPoint, fallbackPasteboardURLs: draggedURLs)
    }
}
