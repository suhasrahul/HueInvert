import AppKit
import Carbon
import ScreenCaptureKit

final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate {
    private var statusItem: NSStatusItem!
    private var hotKey: HotKey?
    private var sessions: [CGWindowID: InvertSession] = [:]
    private var pending: Set<CGWindowID> = []
    private var onboarding: OnboardingWindowController?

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

        // First launch, unfinished setup, or permission missing → show the guide.
        let done = UserDefaults.standard.bool(forKey: OnboardingModel.doneKey)
        if !done || !ScreenPermission.isGranted {
            showOnboarding(step: done ? 2 : nil)
        }
    }

    private func showOnboarding(step: Int? = nil) {
        if onboarding == nil { onboarding = OnboardingWindowController(startStep: step) }
        onboarding?.present(step: step)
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

        let keep = NSMenuItem(title: "Keep Pictures Original", action: #selector(toggleKeepPictures), keyEquivalent: "")
        keep.target = self
        keep.state = KeepPictures.isOn ? .on : .off
        keep.toolTip = "Photos and video inside an inverted window keep their real colours."
        menu.addItem(keep)

        menu.addItem(.separator())

        if !ScreenPermission.isGranted {
            let perm = NSMenuItem(title: "⚠︎ Set Up Screen Recording…",
                                  action: #selector(openPermissionSetup), keyEquivalent: "")
            perm.target = self
            menu.addItem(perm)
        }
        let guide = NSMenuItem(title: "Welcome & Setup Guide…", action: #selector(openGuide), keyEquivalent: "")
        guide.target = self
        menu.addItem(guide)
        menu.addItem(.separator())

        menu.addItem(NSMenuItem(title: "Quit HueInvert", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
    }

    @objc private func toggleFromMenu() { toggleFrontmostWindow() }

    @objc private func stopAll() {
        sessions.values.forEach { $0.stop() }
    }

    @objc private func toggleKeepPictures() { KeepPictures.set(!KeepPictures.isOn) }

    @objc private func openPermissionSetup() { showOnboarding(step: 2) }

    @objc private func openGuide() { showOnboarding(step: 0) }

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
                    NotificationCenter.default.post(name: .hueInvertDidInvert, object: nil)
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
        guard !ScreenPermission.isGranted else { NSSound.beep(); return }
        showOnboarding(step: 2)
    }
}
