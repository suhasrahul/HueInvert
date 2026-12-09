import CoreGraphics
import Testing
@testable import HueInvert

@Suite("Which window the shortcut acts on")
struct WindowPickerTests {
    private func win(_ id: CGWindowID, pid: pid_t = 1, _ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat,
                     layer: Int = 0, alpha: Double = 1) -> WindowInfo {
        WindowInfo(id: id, pid: pid, layer: layer, bounds: CGRect(x: x, y: y, width: w, height: h),
                   isOnScreen: true, alpha: alpha)
    }

    /// The displays on the test Mac, in CoreGraphics coordinates.
    private let screens = [CGRect(x: 0, y: 0, width: 1728, height: 1117),
                           CGRect(x: -2560, y: -301, width: 2560, height: 1707)]

    /// The layout full-screen Brave had (front to back): two hidden toolbars parked above
    /// the screen, a tab bar on top of the page, then the real window.
    private var brave: [WindowInfo] {
        [win(48360, 0, -72, 1728, 40), win(48359, 0, -73, 1728, 41), win(54233, 0, 33, 1728, 109),
         win(48358, 0, 33, 1728, 1084)]
    }

    @Test func skipsBrowserBarsAndPicksTheRealWindow() {
        #expect(WindowPicker.target(in: brave, pid: 1, screens: screens)?.id == 48358)
    }

    /// The reported bug: the second press must turn the window back, even with bars on top.
    @Test func secondPressTurnsTheWindowBack() {
        #expect(WindowPicker.invertedToStop(in: brave, pid: 1, inverted: [48358], screens: screens) == 48358)
    }

    @Test func barsAppearingAfterTheFirstPressDontMatter() {
        let before = [win(48358, 0, 33, 1728, 1084)]
        #expect(WindowPicker.target(in: before, pid: 1)?.id == 48358)
        #expect(WindowPicker.invertedToStop(in: brave, pid: 1, inverted: [48358], screens: screens) == 48358)
    }

    @Test func aPopUpOverTheInvertedWindowStillTurnsItBack() {
        let windows = [win(9, 400, 300, 500, 400), win(1, 0, 0, 1400, 900)]  // dialog over main window
        #expect(WindowPicker.invertedToStop(in: windows, pid: 1, inverted: [1]) == 1)
    }

    @Test func aSecondWindowOfTheSameAppGetsInvertedNotTheFirstUndone() {
        // Small Finder window in front, a big inverted one behind it in another spot.
        let windows = [win(2, 1500, 100, 600, 400), win(1, 0, 0, 1400, 900)]
        #expect(WindowPicker.invertedToStop(in: windows, pid: 1, inverted: [1]) == nil)
        #expect(WindowPicker.target(in: windows, pid: 1)?.id == 2)
    }

    @Test func aSmallWindowInFrontOfABigOneIsStillPicked() {
        let windows = [win(2, 200, 200, 600, 400), win(1, 0, 0, 1400, 900)]
        #expect(WindowPicker.target(in: windows, pid: 1)?.id == 2)
    }

    @Test func ignoresWindowsParkedOffScreen() {
        let windows = [win(3, 0, -72, 1728, 40), win(1, 100, 100, 800, 600)]
        #expect(WindowPicker.target(in: windows, pid: 1, screens: screens)?.id == 1)
    }

    @Test func picksWindowsOnTheSecondDisplay() {
        let windows = [win(4, -2000, 100, 900, 700), win(1, 100, 100, 800, 600)]
        #expect(WindowPicker.target(in: windows, pid: 1, screens: screens)?.id == 4)
    }

    @Test func ignoresOtherAppsTinyInvisibleAndNonNormalWindows() {
        let windows = [win(5, pid: 2, 0, 0, 800, 600), win(6, 0, 0, 30, 30), win(7, 0, 0, 800, 600, alpha: 0),
                       win(8, 0, 0, 800, 600, layer: 3), win(1, 0, 0, 800, 600)]
        #expect(WindowPicker.target(in: windows, pid: 1)?.id == 1)
        #expect(WindowPicker.target(in: [win(5, pid: 2, 0, 0, 800, 600)], pid: 1) == nil)
    }

    @Test func nothingInvertedMeansNothingToStop() {
        #expect(WindowPicker.invertedToStop(in: brave, pid: 1, inverted: []) == nil)
        #expect(WindowPicker.invertedToStop(in: brave, pid: 1, inverted: [999]) == nil)
    }
}
