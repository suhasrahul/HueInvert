import AppKit
import SwiftUI

/// Hosts the onboarding in a native window with traffic lights floating over the artwork.
final class OnboardingWindowController: NSWindowController, NSWindowDelegate {
    private let model: OnboardingModel

    init(startStep: Int? = nil) {
        model = OnboardingModel(startStep: startStep)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 760, height: 540),
                              styleMask: [.titled, .closable, .miniaturizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.title = "Welcome to HueInvert"
        window.isMovableByWindowBackground = true
        window.appearance = NSAppearance(named: .darkAqua)
        window.backgroundColor = NSColor(srgbRed: 0.08, green: 0.05, blue: 0.16, alpha: 1)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: OnboardingView(model: model))
        window.center()
        super.init(window: window)
        window.delegate = self
        model.onFinish = { [weak self] in self?.close() }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func present(step: Int? = nil) {
        if let step { model.step = step }
        model.permissionGranted = ScreenPermission.isGranted
        Task { @MainActor [model] in model.permissionGranted = await ScreenPermission.confirm() }
        // Show in the Dock / ⌘-Tab while the guide is open.
        NSApp.setActivationPolicy(.regular)
        showWindow(nil)
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    func windowWillClose(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)
    }
}
