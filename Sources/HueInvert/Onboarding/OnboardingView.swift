import Combine
import SwiftUI

/// State of the one-screen setup.
final class OnboardingModel: ObservableObject {
    static let doneKey = "onboardingDone"

    @Published var granted = ScreenPermission.isGranted
    /// True once the user pressed "Allow" in this run.
    @Published var askedThisRun = false
    @Published var invertedOnce = false
    @Published var launchAtLogin = LoginItem.isEnabled

    var onFinish: () -> Void = {}

    var phase: SetupLogic.PermissionPhase {
        SetupLogic.phase(granted: granted, askedThisRun: askedThisRun, askedBefore: ScreenPermission.askedBefore)
    }

    func allow() {
        ScreenPermission.requestAndOpenSettings()
        askedThisRun = true
    }

    func refresh() {
        granted = ScreenPermission.isGranted
        launchAtLogin = LoginItem.isEnabled
    }

    func finish() {
        UserDefaults.standard.set(true, forKey: Self.doneKey)
        onFinish()
    }
}

/// One screen, two steps: allow Screen Recording, then try option + shift + I.
struct OnboardingView: View {
    @ObservedObject var model: OnboardingModel
    /// Notices the switch being flipped while the window is open.
    private let poll = Timer.publish(every: 1.5, on: .main, in: .common).autoconnect()

    var body: some View {
        ZStack {
            LofiBackground()

            VStack(alignment: .leading, spacing: 16) {
                header

                permissionRow
                tryItRow
                loginRow

                Spacer(minLength: 0)

                HStack {
                    Text("Nothing leaves your Mac: no network code, frames stay in GPU memory.")
                        .font(.system(size: 11)).foregroundStyle(Lofi.dim)
                    Spacer()
                    Button("Done") { model.finish() }
                        .controlSize(.large)
                        .buttonStyle(.borderedProminent).tint(Lofi.hotPink)
                        .keyboardShortcut(.defaultAction)
                }
            }
            .padding(.horizontal, 36)
            .padding(.top, 40)
            .padding(.bottom, 24)
        }
        .frame(width: 600, height: 520)
        .preferredColorScheme(.dark)
        .onReceive(poll) { _ in
            if !model.granted, ScreenPermission.isGranted {
                withAnimation(.spring) { model.granted = true }
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            model.refresh()
        }
        .onReceive(NotificationCenter.default.publisher(for: .hueInvertDidInvert)) { _ in
            withAnimation(.spring) {
                model.invertedOnce = true
                model.granted = true
            }
        }
    }

    private var header: some View {
        HStack(spacing: 16) {
            Image(nsImage: NSApp.applicationIconImage)
                .resizable().frame(width: 64, height: 64)
                .shadow(color: Lofi.hotPink.opacity(0.45), radius: 16)
            VStack(alignment: .leading, spacing: 4) {
                Text("Set up HueInvert").font(Lofi.mono(26, .bold)).foregroundStyle(Lofi.cream)
                Text("Dark mode for any window. White turns black, colours stay.")
                    .font(.system(size: 13)).foregroundStyle(Lofi.cream.opacity(0.8))
            }
        }
    }

    // MARK: rows

    private var permissionRow: some View {
        row(number: 1, done: model.phase == .ready) {
            VStack(alignment: .leading, spacing: 6) {
                Text("Allow Screen Recording").font(.system(size: 14, weight: .semibold))
                switch model.phase {
                case .ready:
                    Text("Done. HueInvert can see the window you pick.")
                        .font(.system(size: 12)).foregroundStyle(Lofi.dim)
                case .allow:
                    Text("Click Allow, then turn on **HueInvert** in System Settings. Accessibility isn't needed.")
                        .font(.system(size: 12)).foregroundStyle(Lofi.dim)
                case .fixStale:
                    Text("The switch may look on already, but it belongs to an older version. Click Allow to reset it, then turn **HueInvert** on again.")
                        .font(.system(size: 12)).foregroundStyle(Lofi.dim)
                case .restart:
                    Text("Turned **HueInvert** on? macOS applies it after a restart. If macOS offers **Quit & Reopen**, that works too.")
                        .font(.system(size: 12)).foregroundStyle(Lofi.dim)
                }
            }
        } action: {
            switch model.phase {
            case .ready:
                EmptyView()
            case .allow, .fixStale:
                Button("Allow…") { model.allow() }
                    .controlSize(.large).buttonStyle(.borderedProminent).tint(Lofi.lilac.opacity(0.85))
            case .restart:
                VStack(alignment: .trailing, spacing: 6) {
                    Button("Restart HueInvert") { ScreenPermission.relaunch() }
                        .controlSize(.large).buttonStyle(.borderedProminent).tint(Lofi.lilac.opacity(0.85))
                    Button("Open Settings again") { ScreenPermission.openSettings() }
                        .buttonStyle(.link).font(.system(size: 11))
                }
            }
        }
    }

    private var tryItRow: some View {
        row(number: 2, done: model.invertedOnce) {
            VStack(alignment: .leading, spacing: 6) {
                Text("Try it").font(.system(size: 14, weight: .semibold))
                Text(model.invertedOnce
                     ? "Nice. Press option + shift + I again on that window to bring it back."
                     : "Click any bright window (not this one) and press option + shift + I.")
                    .font(.system(size: 12)).foregroundStyle(Lofi.dim)
            }
        } action: {
            HStack(spacing: 6) {
                Keycap(label: "⌥ opt", wide: true)
                Keycap(label: "⇧ shift", wide: true)
                Keycap(label: "I")
            }
            .opacity(model.phase == .ready ? 1 : 0.4)
        }
    }

    private var loginRow: some View {
        GlassCard {
            HStack {
                Image(systemName: "power").foregroundStyle(Lofi.peach)
                Text("Open HueInvert at login").font(.system(size: 13, weight: .semibold))
                Spacer()
                Toggle("", isOn: Binding(
                    get: { model.launchAtLogin },
                    set: { LoginItem.set($0); model.launchAtLogin = LoginItem.isEnabled }
                ))
                .toggleStyle(.switch).labelsHidden().tint(Lofi.hotPink)
            }
        }
    }

    private func row<Text: View, Action: View>(
        number: Int, done: Bool,
        @ViewBuilder text: () -> Text, @ViewBuilder action: () -> Action
    ) -> some View {
        GlassCard {
            HStack(alignment: .center, spacing: 14) {
                ZStack {
                    Circle().fill(done ? Lofi.mint : Lofi.pink).frame(width: 28, height: 28)
                    if done {
                        Image(systemName: "checkmark").font(.system(size: 13, weight: .bold)).foregroundStyle(Lofi.ink)
                    } else {
                        SwiftUI.Text("\(number)").font(Lofi.mono(13, .bold)).foregroundStyle(Lofi.ink)
                    }
                }
                text().foregroundStyle(Lofi.cream).fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 8)
                action()
            }
        }
    }
}
