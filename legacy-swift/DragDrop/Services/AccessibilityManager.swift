import AppKit
import ApplicationServices

/// Manages Accessibility (AX) permission checking, user alerts, and deep-linking to System Settings.
final class AccessibilityManager {
    static let shared = AccessibilityManager()

    /// Notification posted whenever the Accessibility trust state changes.
    static let trustStateDidChangeNotification = Notification.Name("AccessibilityManagerTrustStateDidChange")

    private var pollTimer: Timer?
    private(set) var lastKnownTrustState: Bool = false

    private init() {
        lastKnownTrustState = checkIsProcessTrusted(prompt: false)
    }

    /// Checks whether the current process is trusted for Accessibility events using `AXIsProcessTrustedWithOptions`.
    /// - Parameter prompt: Whether macOS should also register/prompt the process in the Accessibility list.
    @discardableResult
    func checkIsProcessTrusted(prompt: Bool = false) -> Bool {
        let promptKey = "AXTrustedCheckOptionPrompt" as CFString
        let options = [promptKey: prompt as CFBoolean] as CFDictionary
        let trusted = AXIsProcessTrustedWithOptions(options)
        if trusted != lastKnownTrustState {
            lastKnownTrustState = trusted
            NotificationCenter.default.post(name: Self.trustStateDidChangeNotification, object: self)
        }
        return trusted
    }

    /// Checks Accessibility permission on launch and presents a clear instructional alert if not yet granted.
    func checkAndPromptOnLaunchIfNeeded() {
        let isTrusted = checkIsProcessTrusted(prompt: false)
        startPollingTrustStateIfNeeded()
        guard !isTrusted else { return }
        presentAccessibilityPermissionAlert()
    }

    /// Presents a user-facing AppKit alert explaining how to enable Accessibility access,
    /// with a primary button that opens System Settings > Privacy & Security > Accessibility directly.
    func presentAccessibilityPermissionAlert() {
        NSApp.activate(ignoringOtherApps: true)

        let alert = NSAlert()
        alert.alertStyle = .informational
        alert.messageText = "Accessibility Access Required"
        alert.informativeText = """
        DragDrop needs Accessibility permission to detect when you hold the Shift key while dragging files in Finder.

        Please enable DragDrop in:
        System Settings → Privacy & Security → Accessibility
        """
        alert.addButton(withTitle: "Open System Settings")
        alert.addButton(withTitle: "Later")

        let response = alert.runModal()
        if response == .alertFirstButtonReturn {
            // Trigger AX registration so the app appears in the Accessibility list, then open the pane.
            _ = checkIsProcessTrusted(prompt: true)
            openAccessibilitySettingsPane()
        }
    }

    /// Opens `System Settings > Privacy & Security > Accessibility` directly.
    func openAccessibilitySettingsPane() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(url)
        }
    }

    /// Polls briefly while untrusted so the app automatically activates monitoring once granted in System Settings.
    func startPollingTrustStateIfNeeded() {
        pollTimer?.invalidate()
        pollTimer = Timer.scheduledTimer(withTimeInterval: 1.5, repeats: true) { [weak self] timer in
            guard let self = self else {
                timer.invalidate()
                return
            }
            if self.checkIsProcessTrusted(prompt: false) {
                timer.invalidate()
                self.pollTimer = nil
            }
        }
    }
}
