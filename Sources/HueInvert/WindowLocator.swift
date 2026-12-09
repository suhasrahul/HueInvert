import AppKit
import CoreGraphics

struct WindowInfo {
    let id: CGWindowID
    let pid: pid_t
    let layer: Int
    /// Global coordinates, origin at top-left of the primary display (CoreGraphics space).
    let bounds: CGRect
    let isOnScreen: Bool
    var alpha: Double = 1
}

/// Picks which window the shortcut acts on. Pure logic, so it can be tested.
enum WindowPicker {
    /// The window of `pid` to invert: the frontmost real window. Skips tiny windows,
    /// invisible ones, ones parked off screen (the hidden toolbar of a full-screen browser),
    /// and thin bars on top of a bigger window of the same app (tab strips, tooltips).
    /// `screens` are the displays in CoreGraphics coordinates; nil skips that check.
    static func target(in windows: [WindowInfo], pid: pid_t, screens: [CGRect]? = nil) -> WindowInfo? {
        let own = windows.filter { w in
            w.pid == pid && w.layer == 0 && w.alpha > 0.05
                && (screens?.contains { $0.intersects(w.bounds) } ?? true)
        }
        for (i, w) in own.enumerated() {
            guard w.bounds.width > 40, w.bounds.height > 40 else { continue }
            let behind = own[(i + 1)...]
            let isBarOnTop = behind.contains { big in
                big.bounds.contains(w.bounds)
                    && (w.bounds.height < big.bounds.height * 0.25 || w.bounds.width < big.bounds.width * 0.25)
            }
            if !isBarOnTop { return w }
        }
        return nil
    }

    /// The inverted window the shortcut should turn back, if any: the target itself, or an
    /// inverted window the target sits on top of (a pop-up or bar of the same app). Checked
    /// before inverting, so a second press un-inverts whatever the app put on top meanwhile.
    /// Another window of the same app that is merely open behind is left alone.
    static func invertedToStop(in windows: [WindowInfo], pid: pid_t, inverted: Set<CGWindowID>,
                               screens: [CGRect]? = nil) -> CGWindowID? {
        guard let inv = windows.first(where: { $0.pid == pid && inverted.contains($0.id) }) else { return nil }
        guard let t = target(in: windows, pid: pid, screens: screens) else { return inv.id }
        if t.id == inv.id || inv.bounds.contains(t.bounds) { return inv.id }
        return nil
    }
}

/// Window queries via CGWindowList (no Accessibility permission needed).
enum WindowLocator {
    /// The frontmost app (other than ourselves) and its on-screen windows, front to back.
    static func frontmostAppWindows() -> (pid: pid_t, windows: [WindowInfo])? {
        guard let app = NSWorkspace.shared.frontmostApplication,
              app.processIdentifier != getpid() else { return nil }
        // CGWindowList returns windows in front-to-back order.
        return (app.processIdentifier, windows([.optionOnScreenOnly, .excludeDesktopElements], relativeTo: kCGNullWindowID))
    }

    static func info(for id: CGWindowID) -> WindowInfo? {
        windows([.optionIncludingWindow], relativeTo: id).first
    }

    /// IDs of on-screen windows above `id`, front-to-back (so `.last` sits directly above it).
    static func windowIDsAbove(_ id: CGWindowID) -> [CGWindowID] {
        windows([.optionOnScreenAboveWindow], relativeTo: id).map(\.id)
    }

    /// All displays in CoreGraphics global coordinates (top-left origin).
    static func screenRects() -> [CGRect] {
        let primaryHeight = NSScreen.screens.first?.frame.height ?? 0
        return NSScreen.screens.map { f in
            CGRect(x: f.frame.minX, y: primaryHeight - f.frame.maxY, width: f.frame.width, height: f.frame.height)
        }
    }

    /// Converts CoreGraphics global (top-left origin) to Cocoa global (bottom-left origin).
    static func cocoaFrame(fromCG rect: CGRect) -> NSRect {
        let primaryHeight = NSScreen.screens.first?.frame.height ?? 0
        return NSRect(x: rect.minX, y: primaryHeight - rect.maxY, width: rect.width, height: rect.height)
    }

    private static func windows(_ options: CGWindowListOption, relativeTo id: CGWindowID) -> [WindowInfo] {
        guard let list = CGWindowListCopyWindowInfo(options, id) as? [[String: Any]] else { return [] }
        return list.compactMap(parse)
    }

    private static func parse(_ d: [String: Any]) -> WindowInfo? {
        guard let id = d[kCGWindowNumber as String] as? CGWindowID,
              let pid = d[kCGWindowOwnerPID as String] as? pid_t,
              let boundsDict = d[kCGWindowBounds as String] as? NSDictionary,
              let bounds = CGRect(dictionaryRepresentation: boundsDict as CFDictionary) else { return nil }
        return WindowInfo(id: id,
                          pid: pid,
                          layer: d[kCGWindowLayer as String] as? Int ?? 0,
                          bounds: bounds,
                          isOnScreen: d[kCGWindowIsOnscreen as String] as? Bool ?? false,
                          alpha: d[kCGWindowAlpha as String] as? Double ?? 1)
    }
}
