import Foundation

/// The decisions behind the setup window, kept free of UI so they can be tested.
enum SetupLogic {
    /// What the setup window shows for the Screen Recording row.
    enum PermissionPhase: Equatable {
        /// Never asked: show "Allow".
        case allow
        /// Asked in this run but macOS hasn't applied it yet: show "Restart HueInvert".
        case restart
        /// Asked in an earlier run and still blocked: the switch in System Settings is
        /// probably stale. "Allow" resets it first.
        case fixStale
        /// Granted.
        case ready
    }

    enum AllowAction: Equatable {
        case none
        case request
        case resetThenRequest
    }

    static func phase(granted: Bool, askedThisRun: Bool, askedBefore: Bool) -> PermissionPhase {
        if granted { return .ready }
        if askedThisRun { return .restart }
        return askedBefore ? .fixStale : .allow
    }

    static func allowAction(granted: Bool, askedBefore: Bool) -> AllowAction {
        if granted { return .none }
        return askedBefore ? .resetThenRequest : .request
    }

    /// Open the setup window at launch on first run or while the permission is missing.
    static func showSetupAtLaunch(done: Bool, granted: Bool) -> Bool {
        !done || !granted
    }
}
