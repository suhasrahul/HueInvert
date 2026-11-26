import AppKit
import Carbon
import ScreenCaptureKit

final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate {
    private var statusItem: NSStatusItem!
    private var hotKey: HotKey?
    private var sessions: [CGWindowID: InvertSession] = [:]
    private var pending: Set<CGWindowID> = []

    func applicationDidFinishLaunching(_ notification: Notification) {
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        statusItem.button?.image = NSImage(systemSymbolName: "circle.lefthalf.filled",
                                           accessibilityDescription: "HueInvert")
        let menu = NSMenu()
        menu.delegate = self
        statusItem.menu = menu

        // ⌃I toggles the frontmost window.
        hotKey = HotKey(keyCode: kVK_ANSI_I, modifiers: controlKey) { [weak self] in
            self?.toggleFrontmostWindow()
        }
        if hotKey == nil { NSLog("HueInvert: could not register ⌃I (already in use?)") }

        if !CGPreflightScreenCaptureAccess() {
            CGRequestScreenCaptureAccess()
        }
    }

    // MARK: - Menu

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()

        let toggle = NSMenuItem(title: "Toggle Frontmost Window", action: #selector(toggleFromMenu), keyEquivalent: "i")
        toggle.keyEquivalentModifierMask = [.control]
        toggle.target = self
        menu.addItem(toggle)

        let stopAll = NSMenuItem(title: "Restore All Windows (\(sessions.count) inverted)",
                                 action: #selector(stopAll), keyEquivalent: "")
        stopAll.target = self
        stopAll.isEnabled = !sessions.isEmpty
        menu.addItem(stopAll)

        menu.addItem(.separator())

        if !CGPreflightScreenCaptureAccess() {
            let perm = NSMenuItem(title: "Grant Screen Recording Permission…",
                                  action: #selector(openScreenRecordingSettings), keyEquivalent: "")
            perm.target = self
            menu.addItem(perm)
            menu.addItem(.separator())
        }

        menu.addItem(NSMenuItem(title: "Quit HueInvert", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
    }

    @objc private func toggleFromMenu() { toggleFrontmostWindow() }

    @objc private func stopAll() {
        sessions.values.forEach { $0.stop() }
    }

    @objc private func openScreenRecordingSettings() {
        CGRequestScreenCaptureAccess()
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") {
            NSWorkspace.shared.open(url)
        }
    }

    // MARK: - Toggling

    func toggleFrontmostWindow() {
        guard let info = WindowLocator.frontmostWindow() else { NSSound.beep(); return }

        if let session = sessions[info.id] {
            session.stop()
            return
        }
        guard !pending.contains(info.id) else { return }
        pending.insert(info.id)

        Task { @MainActor in
            defer { self.pending.remove(info.id) }
            do {
                let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
                guard let scWindow = content.windows.first(where: { $0.windowID == info.id }) else {
                    NSSound.beep()
                    return
                }
                let session = InvertSession(window: scWindow)
                session.onEnd = { s in self.sessions[s.windowID] = nil }
                self.sessions[info.id] = session
                do {
                    try await session.start()
                } catch {
                    self.sessions[info.id] = nil
                    throw error
                }
            } catch {
                NSLog("HueInvert: failed to start capture: \(error)")
                self.showPermissionAlertIfNeeded()
            }
        }
    }

    private func showPermissionAlertIfNeeded() {
        guard !CGPreflightScreenCaptureAccess() else { NSSound.beep(); return }
        let alert = NSAlert()
        alert.messageText = "HueInvert needs Screen Recording permission"
        alert.informativeText = "It reads a window's pixels to draw an inverted copy on top. Enable HueInvert in System Settings → Privacy & Security → Screen & System Audio Recording, then relaunch the app."
        alert.addButton(withTitle: "Open Settings")
        alert.addButton(withTitle: "Cancel")
        NSApp.activate(ignoringOtherApps: true)
        if alert.runModal() == .alertFirstButtonReturn { openScreenRecordingSettings() }
    }
}
