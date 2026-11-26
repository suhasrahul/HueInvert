import AppKit
import CoreGraphics

struct WindowInfo {
    let id: CGWindowID
    let pid: pid_t
    let layer: Int
    /// Global coordinates, origin at top-left of the primary display (CoreGraphics space).
    let bounds: CGRect
    let isOnScreen: Bool
}

/// Window queries via CGWindowList (no Accessibility permission needed).
enum WindowLocator {
    /// Topmost normal-layer window of the frontmost app (other than ourselves).
    static func frontmostWindow() -> WindowInfo? {
        guard let app = NSWorkspace.shared.frontmostApplication,
              app.processIdentifier != getpid() else { return nil }
        let pid = app.processIdentifier
        // CGWindowList returns windows in front-to-back order.
        return windows([.optionOnScreenOnly, .excludeDesktopElements], relativeTo: kCGNullWindowID)
            .first { $0.pid == pid && $0.layer == 0 && $0.bounds.width > 40 && $0.bounds.height > 40 }
    }

    static func info(for id: CGWindowID) -> WindowInfo? {
        windows([.optionIncludingWindow], relativeTo: id).first
    }

    /// IDs of on-screen windows above `id`, front-to-back (so `.last` sits directly above it).
    static func windowIDsAbove(_ id: CGWindowID) -> [CGWindowID] {
        windows([.optionOnScreenAboveWindow], relativeTo: id).map(\.id)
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
                          isOnScreen: d[kCGWindowIsOnscreen as String] as? Bool ?? false)
    }
}
