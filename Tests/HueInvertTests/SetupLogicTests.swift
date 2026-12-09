import Testing
@testable import HueInvert

@Suite("Setup decisions")
struct SetupLogicTests {
    @Test func firstRunAsksToAllow() {
        #expect(SetupLogic.phase(granted: false, askedThisRun: false, askedBefore: false) == .allow)
        #expect(SetupLogic.allowAction(granted: false, askedBefore: false) == .request)
    }

    @Test func afterAllowingItAsksForARestart() {
        #expect(SetupLogic.phase(granted: false, askedThisRun: true, askedBefore: true) == .restart)
    }

    /// The bug from 2.1.0: the switch looked on (left over from 2.0.1) but this build was
    /// blocked, and the guide wouldn't move on. Now "Allow" resets the stale entry first.
    @Test func staleSwitchFromAnOlderBuildIsReset() {
        #expect(SetupLogic.phase(granted: false, askedThisRun: false, askedBefore: true) == .fixStale)
        #expect(SetupLogic.allowAction(granted: false, askedBefore: true) == .resetThenRequest)
    }

    @Test func grantedIsReadyAndNeedsNoAction() {
        for asked in [false, true] {
            for thisRun in [false, true] {
                #expect(SetupLogic.phase(granted: true, askedThisRun: thisRun, askedBefore: asked) == .ready)
            }
            #expect(SetupLogic.allowAction(granted: true, askedBefore: asked) == .none)
        }
    }

    @Test func setupWindowAtLaunch() {
        #expect(SetupLogic.showSetupAtLaunch(done: false, granted: false))
        #expect(SetupLogic.showSetupAtLaunch(done: false, granted: true))
        #expect(SetupLogic.showSetupAtLaunch(done: true, granted: false))
        #expect(!SetupLogic.showSetupAtLaunch(done: true, granted: true))
    }
}
