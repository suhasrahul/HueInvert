import AppKit
import ScreenCaptureKit
import ServiceManagement

extension Notification.Name {
    /// Posted after a window was successfully inverted.
    static let hueInvertDidInvert = Notification.Name("HueInvertDidInvert")
}

/// Screen Recording permission helpers.
///
/// macOS only re-evaluates this permission when the app starts, so after flipping the
/// switch in System Settings the app must be relaunched. And because TCC remembers the
/// app's code signature, a switch left over from an older build can show "on" while
/// the current build is still denied: `reset()` clears such stale entries.
enum ScreenPermission {
    static var isGranted: Bool { CGPreflightScreenCaptureAccess() }

    /// Triggers the system prompt (first time only) and adds HueInvert to the list in Settings.
    static func request() {
        CGRequestScreenCaptureAccess()
    }

    static func openSettings() {
        let urls = [
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_ScreenCapture",
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        ]
        for s in urls {
            if let url = URL(string: s), NSWorkspace.shared.open(url) { return }
        }
    }

    /// Removes every Screen Recording entry for HueInvert (including stale ones from older builds).
    static func reset() {
        guard let bundleID = Bundle.main.bundleIdentifier else { return }
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/tccutil")
        p.arguments = ["reset", "ScreenCapture", bundleID]
        try? p.run()
        p.waitUntilExit()
    }

    /// Quits and reopens this exact copy of the app.
    static func relaunch() {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/sh")
        p.arguments = ["-c", "sleep 0.8; /usr/bin/open \"$0\"", Bundle.main.bundlePath]
        try? p.run()
        NSApp.terminate(nil)
    }
}

enum LoginItem {
    static var isEnabled: Bool { SMAppService.mainApp.status == .enabled }

    static func set(_ enabled: Bool) {
        do {
            if enabled { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
        } catch {
            NSLog("HueInvert: login item change failed: \(error)")
        }
    }
}
