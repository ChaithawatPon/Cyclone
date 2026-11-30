import AppKit

/// Manages the macOS menu bar `NSStatusItem` and its status/action menu.
final class StatusBarController: NSObject {
    private let statusItem: NSStatusItem
    private let menu = NSMenu()

    private let accessibilityMenuItem = NSMenuItem(title: "Checking Accessibility…", action: nil, keyEquivalent: "")
    private let lastConversionMenuItem = NSMenuItem(title: "Last Conversion: None", action: nil, keyEquivalent: "")

    private var lastConvertedURLs: [URL] = []

    /// Callback invoked when the user clicks "Preview Radial Wheel" in the menu.
    var onPreviewWheelRequested: (() -> Void)?

    override init() {
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        super.init()
        configureStatusButton()
        configureMenu()
        updateAccessibilityStatus()

        NotificationCenter.default.addObserver(
            self,
            selector: #selector(handleTrustStateChanged),
            name: AccessibilityManager.trustStateDidChangeNotification,
            object: nil
        )
    }

    deinit {
        NotificationCenter.default.removeObserver(self)
    }

    private func configureStatusButton() {
        guard let button = statusItem.button else { return }
        if let image = NSImage(
            systemSymbolName: "circle.hexagongrid.fill",
            accessibilityDescription: "DragDrop Image Converter"
        ) {
            image.isTemplate = true
            button.image = image
        } else {
            button.title = "🔄"
        }
        button.toolTip = "DragDrop — Hold Shift while dragging an image in Finder"
    }

    private func configureMenu() {
        let headerItem = NSMenuItem(title: "DragDrop Image Converter", action: nil, keyEquivalent: "")
        headerItem.isEnabled = false
        menu.addItem(headerItem)

        let hintItem = NSMenuItem(title: "Hold ⇧ Shift while dragging a file in Finder", action: nil, keyEquivalent: "")
        hintItem.isEnabled = false
        menu.addItem(hintItem)

        menu.addItem(.separator())

        accessibilityMenuItem.target = self
        accessibilityMenuItem.action = #selector(handleAccessibilityMenuClicked)
        menu.addItem(accessibilityMenuItem)

        let formatsTitle = ImageFormat.allCases.map(\.displayName).joined(separator: " · ")
        let formatsItem = NSMenuItem(title: "Formats: \(formatsTitle)", action: nil, keyEquivalent: "")
        formatsItem.isEnabled = false
        menu.addItem(formatsItem)

        menu.addItem(.separator())

        lastConversionMenuItem.target = self
        lastConversionMenuItem.action = #selector(revealLastConversionInFinder)
        lastConversionMenuItem.isEnabled = false
        menu.addItem(lastConversionMenuItem)

        let previewItem = NSMenuItem(
            title: "Preview Radial Wheel",
            action: #selector(handlePreviewWheelClicked),
            keyEquivalent: "p"
        )
        previewItem.target = self
        menu.addItem(previewItem)

        menu.addItem(.separator())

        let quitItem = NSMenuItem(
            title: "Quit DragDrop",
            action: #selector(handleQuitClicked),
            keyEquivalent: "q"
        )
        quitItem.target = self
        menu.addItem(quitItem)

        statusItem.menu = menu
    }

    /// Updates the menu item reflecting whether Accessibility access is currently granted.
    func updateAccessibilityStatus() {
        let trusted = AccessibilityManager.shared.checkIsProcessTrusted(prompt: false)
        if trusted {
            accessibilityMenuItem.title = "Accessibility: Granted ✓"
        } else {
            accessibilityMenuItem.title = "⚠️ Grant Accessibility Permission…"
        }
    }

    /// Updates the menu and plays feedback when a conversion finishes.
    func recordConversionResult(
        _ result: Result<[URL], Error>,
        format: String
    ) {
        switch result {
        case .success(let outputURLs):
            lastConvertedURLs = outputURLs
            if let first = outputURLs.first {
                if outputURLs.count == 1 {
                    lastConversionMenuItem.title = "Reveal \(first.lastPathComponent) in Finder"
                } else {
                    lastConversionMenuItem.title = "Reveal \(outputURLs.count) converted (\(format)) in Finder"
                }
                lastConversionMenuItem.isEnabled = true
            }
            NSSound(named: NSSound.Name("Glass"))?.play()

        case .failure(let error):
            NSSound.beep()
            lastConversionMenuItem.title = "Conversion Failed: \(error.localizedDescription)"
            lastConversionMenuItem.isEnabled = false
        }
    }

    // MARK: - Actions

    @objc private func handleTrustStateChanged() {
        updateAccessibilityStatus()
    }

    @objc private func handleAccessibilityMenuClicked() {
        let trusted = AccessibilityManager.shared.checkIsProcessTrusted(prompt: false)
        if trusted {
            AccessibilityManager.shared.openAccessibilitySettingsPane()
        } else {
            AccessibilityManager.shared.presentAccessibilityPermissionAlert()
        }
    }

    @objc private func revealLastConversionInFinder() {
        guard !lastConvertedURLs.isEmpty else { return }
        NSWorkspace.shared.activateFileViewerSelecting(lastConvertedURLs)
    }

    @objc private func handlePreviewWheelClicked() {
        onPreviewWheelRequested?()
    }

    @objc private func handleQuitClicked() {
        NSApp.terminate(nil)
    }
}
