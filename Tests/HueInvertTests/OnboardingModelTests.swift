import Foundation
import Testing
@testable import HueInvert

@Suite("Setup window model", .serialized)
struct OnboardingModelTests {
    @Test func doneIsSavedAndTheWindowCloses() {
        let defaults = UserDefaults.standard
        let saved = defaults.object(forKey: OnboardingModel.doneKey)
        defer { defaults.set(saved, forKey: OnboardingModel.doneKey) }
        defaults.set(false, forKey: OnboardingModel.doneKey)

        let model = OnboardingModel()
        var closed = false
        model.onFinish = { closed = true }
        model.finish()
        #expect(closed)
        #expect(defaults.bool(forKey: OnboardingModel.doneKey))
    }

    @Test func aSuccessfulCaptureCountsAsGranted() {
        ScreenPermission.markWorking()
        #expect(ScreenPermission.isGranted)
        let model = OnboardingModel()
        #expect(model.phase == .ready)
    }
}
