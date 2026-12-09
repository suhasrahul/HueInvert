import AppKit
import Carbon
import ScreenCaptureKit
import os

private let log = Logger(subsystem: "dev.hueinvert.HueInvert", category: "toggle")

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

        // ⌥⇧I (option + shift + I) toggles the frontmost window.
        hotKey = HotKey(keyCode: kVK_ANSI_I, modifiers: optionKey | shiftKey) { [weak self] in
            self?.toggleFrontmostWindow()
        }
        if hotKey == nil { NSLog("HueInvert: could not register ⌥⇧I (already in use?)") }

        // First launch or permission missing → show the setup window.
        let done = UserDefaults.standard.bool(forKey: OnboardingModel.doneKey)
        if SetupLogic.showSetupAtLaunch(done: done, granted: ScreenPermission.isGranted) {
            showOnboarding()
        }
    }

    private func showOnboarding() {
        if onboarding == nil { onboarding = OnboardingWindowController() }
        onboarding?.present()
    }

    // MARK: - Menu

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()

        let toggle = NSMenuItem(title: "Toggle Frontmost Window", action: #selector(toggleFromMenu), keyEquivalent: "i")
        toggle.keyEquivalentModifierMask = [.option, .shift]
        toggle.target = self
        menu.addItem(toggle)

        let stopAll = NSMenuItem(title: "Restore All Windows (\(sessions.count) inverted)",
                                 action: #selector(stopAll), keyEquivalent: "")
        stopAll.target = self
        stopAll.isEnabled = !sessions.isEmpty
        menu.addItem(stopAll)

        menu.addItem(.separator())

        if !ScreenPermission.isGranted {
            let perm = NSMenuItem(title: "⚠︎ Set Up Screen Recording…",
                                  action: #selector(openPermissionSetup), keyEquivalent: "")
            perm.target = self
            menu.addItem(perm)
        }
        let guide = NSMenuItem(title: "Setup…", action: #selector(openGuide), keyEquivalent: "")
        guide.target = self
        menu.addItem(guide)
        menu.addItem(.separator())

        menu.addItem(NSMenuItem(title: "Quit HueInvert", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
    }

    @objc private func toggleFromMenu() { toggleFrontmostWindow() }

    @objc private func stopAll() {
        sessions.values.forEach { $0.stop() }
    }

    @objc private func openPermissionSetup() { showOnboarding() }

    @objc private func openGuide() { showOnboarding() }

    // MARK: - Toggling

    func toggleFrontmostWindow() {
        guard let (pid, windows) = WindowLocator.frontmostAppWindows() else {
            log.notice("toggle: no front app (front is \(NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "none", privacy: .public))")
            NSSound.beep()
            return
        }

        let screens = WindowLocator.screenRects()

        // Already inverted? Turn it back.
        if let id = WindowPicker.invertedToStop(in: windows, pid: pid, inverted: Set(sessions.keys), screens: screens) {
            log.notice("toggle: restore \(id)")
            sessions[id]?.stop()
            return
        }
        guard let info = WindowPicker.target(in: windows, pid: pid, screens: screens) else {
            log.notice("toggle: no window to invert")
            NSSound.beep()
            return
        }
        log.notice("toggle: invert \(info.id)")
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
                    ScreenPermission.markWorking()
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
        if ScreenPermission.isGranted { NSSound.beep() } else { showOnboarding() }
    }
}
