import AppKit
import CoreMedia
import os
import QuartzCore
import ScreenCaptureKit

/// Captures one window with ScreenCaptureKit and paints a hue-preserving inverted copy
/// into an overlay that follows the window around.
///
/// Threading: frames arrive and are rendered on `renderQueue`; window tracking runs on the
/// main thread, driven by the display's refresh (CADisplayLink).
final class InvertSession: NSObject, SCStreamOutput, SCStreamDelegate {
    let windowID: CGWindowID
    var onEnd: ((InvertSession) -> Void)?

    private let scWindow: SCWindow
    private let overlay = OverlayWindow()
    private let renderQueue = DispatchQueue(label: "hueinvert.render", qos: .userInteractive)
    private var stream: SCStream?
    private var displayLink: CADisplayLink?
    private var lastBounds: CGRect = .null
    private var captureSize: CGSize = .zero
    private var scale: CGFloat = 2
    private var tick = 0
    private var ended = false            // main thread
    private var hasFrame = false         // main thread
    /// Set by `stop()` on the main thread, read by the render queue. A lock rather than
    /// `renderQueue.sync`: the render queue can be waiting on the GPU or the compositor
    /// (seen on external displays), and the main thread must never wait for it.
    private let renderingStopped = OSAllocatedUnfairLock(initialState: false)
    /// At most two frames on the GPU at once; extra frames are dropped instead of queueing up.
    private let framesInFlight = DispatchSemaphore(value: 2)
    private var firstFrameRendered = false // render queue

    init(window: SCWindow) {
        self.windowID = window.windowID
        self.scWindow = window
        super.init()
    }

    @MainActor
    func start() async throws {
        let filter = SCContentFilter(desktopIndependentWindow: scWindow)
        scale = CGFloat(filter.pointPixelScale)
        let bounds = WindowLocator.info(for: windowID)?.bounds ?? scWindow.frame
        let stream = SCStream(filter: filter, configuration: makeConfig(for: bounds.size), delegate: self)
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: renderQueue)
        try await stream.startCapture()
        self.stream = stream

        track(force: true)
        let link = (NSScreen.main ?? NSScreen.screens[0]).displayLink(target: self, selector: #selector(onDisplayLink))
        link.add(to: .main, forMode: .common)   // keeps tracking while menus are open
        displayLink = link
    }

    func stop() {
        guard !ended else { return }
        ended = true
        displayLink?.invalidate()
        displayLink = nil
        renderingStopped.withLock { $0 = true }
        overlay.orderOut(nil)
        stream?.stopCapture { _ in }
        stream = nil
        onEnd?(self)
    }

    private func makeConfig(for size: CGSize) -> SCStreamConfiguration {
        captureSize = size
        let fps = max(60, NSScreen.screens.map(\.maximumFramesPerSecond).max() ?? 60)
        let config = SCStreamConfiguration()
        config.width = max(1, Int((size.width * scale).rounded()))
        config.height = max(1, Int((size.height * scale).rounded()))
        config.pixelFormat = kCVPixelFormatType_32BGRA
        config.colorSpaceName = CGColorSpace.sRGB
        config.minimumFrameInterval = CMTime(value: 1, timescale: CMTimeScale(fps))
        config.queueDepth = 3
        config.showsCursor = false
        config.ignoreShadowsSingleWindow = true
        return config
    }

    // MARK: - Window tracking (main thread)

    @objc private func onDisplayLink() { track(force: false) }

    private func track(force: Bool) {
        guard !ended else { return }
        guard let info = WindowLocator.info(for: windowID) else { stop(); return }  // window closed

        guard info.isOnScreen else {                    // minimized / other Space / hidden app
            if overlay.isVisible { overlay.orderOut(nil) }
            return
        }

        if info.bounds != lastBounds {
            lastBounds = info.bounds
            overlay.setFrame(WindowLocator.cocoaFrame(fromCG: info.bounds), display: false)
            overlay.updateDrawableSize(points: info.bounds.size, scale: scale)
            if info.bounds.size != captureSize {
                stream?.updateConfiguration(makeConfig(for: info.bounds.size)) { error in
                    if let error { NSLog("HueInvert: updateConfiguration failed: \(error)") }
                }
            }
        }

        guard hasFrame else { return }

        // Keep the overlay stacked directly above the target window so that windows of
        // other apps in front of the target also cover the overlay. Querying the stacking
        // order is the expensive part, so it runs every few frames only.
        tick &+= 1
        if !overlay.isVisible {
            overlay.order(.above, relativeTo: Int(windowID))
        } else if force || tick % 4 == 0 {
            let overlayID = CGWindowID(overlay.windowNumber)
            if WindowLocator.windowIDsAbove(windowID).last != overlayID {
                overlay.order(.above, relativeTo: Int(windowID))
            }
        }
    }

    // MARK: - SCStreamOutput (render queue)

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer,
                of type: SCStreamOutputType) {
        guard type == .screen, !renderingStopped.withLock({ $0 }), sampleBuffer.isValid,
              let attachmentsArray = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false)
                as? [[SCStreamFrameInfo: Any]],
              let attachments = attachmentsArray.first,
              let statusRaw = attachments[.status] as? Int,
              SCFrameStatus(rawValue: statusRaw) == .complete,
              let pixelBuffer = sampleBuffer.imageBuffer,
              let surface = CVPixelBufferGetIOSurface(pixelBuffer)?.takeUnretainedValue(),
              let renderer = InvertRenderer.shared else { return }

        let texW = CGFloat(IOSurfaceGetWidth(surface))
        let texH = CGFloat(IOSurfaceGetHeight(surface))
        var crop = CGRect(x: 0, y: 0, width: 1, height: 1)
        if let rectDict = attachments[.contentRect],
           let contentRect = CGRect(dictionaryRepresentation: rectDict as! CFDictionary) {
            let sf = attachments[.scaleFactor] as? CGFloat ?? scale
            let px = CGRect(x: contentRect.minX * sf, y: contentRect.minY * sf,
                            width: contentRect.width * sf, height: contentRect.height * sf)
            if px.width > 1, px.height > 1, px.maxX <= texW + 1, px.maxY <= texH + 1 {
                crop = CGRect(x: px.minX / texW, y: px.minY / texH,
                              width: px.width / texW, height: px.height / texH)
            }
        }

        // Still busy with earlier frames (slow display, GPU busy): skip this one.
        guard framesInFlight.wait(timeout: .now()) == .success else { return }
        let semaphore = framesInFlight
        renderer.render(surface: surface, crop: crop, strength: 1.0, into: overlay.metalLayer) {
            semaphore.signal()
        }

        if !firstFrameRendered {
            firstFrameRendered = true
            DispatchQueue.main.async { [self] in
                hasFrame = true
                track(force: true)
            }
        }
    }

    // MARK: - SCStreamDelegate

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        NSLog("HueInvert: stream stopped: \(error)")
        DispatchQueue.main.async { self.stop() }
    }
}
