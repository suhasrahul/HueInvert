import AppKit
import QuartzCore

/// Transparent, click-through window that sits directly above the target window.
final class OverlayWindow: NSWindow {
    let metalLayer = CAMetalLayer()

    init() {
        super.init(contentRect: .zero, styleMask: .borderless, backing: .buffered, defer: false)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        ignoresMouseEvents = true
        isReleasedWhenClosed = false
        sharingType = .none            // keep the overlay out of screenshots/recordings
        animationBehavior = .none
        level = .normal
        // Follow the target into any Space (incl. full screen); hide during Mission Control.
        collectionBehavior = [.canJoinAllSpaces, .transient, .ignoresCycle, .fullScreenAuxiliary]

        metalLayer.device = InvertRenderer.shared?.device
        metalLayer.pixelFormat = .bgra8Unorm
        metalLayer.isOpaque = false
        metalLayer.framebufferOnly = true
        metalLayer.maximumDrawableCount = 3
        // Present as soon as a frame is ready instead of waiting for the refresh of one
        // particular display: waiting there stalled drawing on external monitors.
        metalLayer.displaySyncEnabled = false
        metalLayer.colorspace = CGColorSpace(name: CGColorSpace.sRGB)

        let view = NSView()
        view.wantsLayer = true
        view.layer = metalLayer
        contentView = view
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    func updateDrawableSize(points: CGSize, scale: CGFloat) {
        metalLayer.contentsScale = scale
        metalLayer.drawableSize = CGSize(width: points.width * scale, height: points.height * scale)
    }
}
