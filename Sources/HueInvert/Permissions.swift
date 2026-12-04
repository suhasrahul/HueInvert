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
    private static let requestedKey = "screenRecordingRequested"
    /// Set once ScreenCaptureKit actually worked in this run: on recent macOS versions
    /// `CGPreflightScreenCaptureAccess` can keep saying "no" after access was granted.
    private static var confirmedByCapture = false

    static var isGranted: Bool { confirmedByCapture || CGPreflightScreenCaptureAccess() }

    /// Called after a capture started fine: we definitely have access.
    static func markWorking() { confirmedByCapture = true }

    /// Like `isGranted`, but if the quick check says no, asks ScreenCaptureKit itself.
    /// Only does that after the user was asked once, so a first launch shows no system prompt
    /// before the guide explains why.
    @MainActor
    static func confirm() async -> Bool {
        if isGranted { return true }
        guard UserDefaults.standard.bool(forKey: requestedKey) else { return false }
        do {
            _ = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
            confirmedByCapture = true
            return true
        } catch {
            return false
        }
    }

    /// Triggers the system prompt (first time only) and adds HueInvert to the list in Settings.
    static func request() {
        UserDefaults.standard.set(true, forKey: requestedKey)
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

    /// Quits and reopens this exact copy of the app. The helper waits until this process
    /// has really exited: `open` on a copy that is still running would only activate it,
    /// and the user would have to launch the app by hand.
    static func relaunch() {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/sh")
        p.arguments = ["-c",
                       "while /bin/kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; sleep 0.3; /usr/bin/open \"$0\"",
                       Bundle.main.bundlePath, String(getpid())]
        try? p.run()
        NSApp.terminate(nil)
        // If something holds termination up, don't leave the user hanging.
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { exit(0) }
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
