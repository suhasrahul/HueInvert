import SwiftUI

final class OnboardingModel: ObservableObject {
    static let stepKey = "onboardingStep"
    static let doneKey = "onboardingDone"
    static let stepCount = 4

    @Published var step: Int {
        didSet { UserDefaults.standard.set(step, forKey: Self.stepKey) }
    }
    @Published var permissionGranted = ScreenPermission.isGranted
    @Published var invertedOnce = false
    @Published var launchAtLogin = LoginItem.isEnabled
    /// True once the user has asked for the permission in this run.
    @Published var askedForPermission = false

    var onFinish: () -> Void = {}

    init(startStep: Int? = nil) {
        step = startStep ?? min(UserDefaults.standard.integer(forKey: Self.stepKey), Self.stepCount - 1)
    }

    var canAdvance: Bool { step != 2 || permissionGranted }

    func next() {
        if step < Self.stepCount - 1 { step += 1 } else { finish() }
    }

    func back() { if step > 0 { step -= 1 } }

    func finish() {
        UserDefaults.standard.set(true, forKey: Self.doneKey)
        UserDefaults.standard.set(0, forKey: Self.stepKey)
        onFinish()
    }
}

struct OnboardingView: View {
    @ObservedObject var model: OnboardingModel

    var body: some View {
        ZStack {
            LofiBackground()

            VStack(spacing: 0) {
                Group {
                    switch model.step {
                    case 0: WelcomeStep()
                    case 1: PrivacyStep()
                    case 2: PermissionStep(model: model)
                    default: TryItStep(model: model)
                    }
                }
                .id(model.step)
                .transition(.asymmetric(insertion: .move(edge: .trailing).combined(with: .opacity),
                                        removal: .move(edge: .leading).combined(with: .opacity)))
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .padding(.horizontal, 44)
                .padding(.top, 30)
                .padding(.bottom, 70)

                footer
                    .padding(.horizontal, 28)
                    .padding(.bottom, 22)
            }
        }
        .frame(width: 760, height: 540)
        .preferredColorScheme(.dark)
        .animation(.spring(response: 0.45, dampingFraction: 0.86), value: model.step)
        .onReceive(NotificationCenter.default.publisher(for: .hueInvertDidInvert)) { _ in
            withAnimation(.spring) { model.invertedOnce = true }
        }
    }

    private var footer: some View {
        HStack {
            HStack(spacing: 8) {
                ForEach(0..<OnboardingModel.stepCount, id: \.self) { i in
                    Capsule()
                        .fill(i == model.step ? Lofi.hotPink : .white.opacity(0.28))
                        .frame(width: i == model.step ? 22 : 7, height: 7)
                }
            }
            Text("step \(model.step + 1)/\(OnboardingModel.stepCount)")
                .font(Lofi.mono(11)).foregroundStyle(Lofi.dim).padding(.leading, 8)

            Spacer()

            if model.step > 0 {
                Button("Back") { model.back() }
                    .controlSize(.large)
                    .keyboardShortcut(.cancelAction)
            }
            Button(model.step == OnboardingModel.stepCount - 1 ? "Start inverting  ☾" : "Continue") { model.next() }
                .controlSize(.large)
                .buttonStyle(.borderedProminent)
                .tint(Lofi.hotPink)
                .disabled(!model.canAdvance)
                .keyboardShortcut(.defaultAction)
        }
    }
}

// MARK: - Step 1: welcome

private struct WelcomeStep: View {
    @State private var float = false

    var body: some View {
        HStack(alignment: .center, spacing: 36) {
            VStack(alignment: .leading, spacing: 16) {
                Image(nsImage: NSApp.applicationIconImage)
                    .resizable().frame(width: 96, height: 96)
                    .shadow(color: Lofi.hotPink.opacity(0.45), radius: 22)
                    .offset(y: float ? -4 : 4)
                    .onAppear {
                        withAnimation(.easeInOut(duration: 2.6).repeatForever(autoreverses: true)) { float = true }
                    }

                Text("HueInvert")
                    .font(Lofi.mono(42, .bold)).foregroundStyle(Lofi.cream)
                Text("flip the light. keep the colour.")
                    .font(Lofi.mono(17)).foregroundStyle(Lofi.pink)

                VStack(alignment: .leading, spacing: 5) {
                    Text("$ hueinvert --vibe lofi").foregroundStyle(Lofi.mint)
                    Text("> dark mode for any single window")
                    Text("> white → black. red stays red.")
                    Text("> one key: ctrl + I")
                }
                .font(Lofi.mono(12.5))
                .foregroundStyle(Lofi.cream.opacity(0.85))
                .padding(14)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Color.black.opacity(0.35), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(.white.opacity(0.1)))
            }
            .frame(maxWidth: 330)

            DemoWindow()
        }
    }
}

/// A mock macOS window that keeps flipping between normal and hue-inverted.
private struct DemoWindow: View {
    @State private var inverted = false
    private let timer = Timer.publish(every: 2.4, on: .main, in: .common).autoconnect()

    private func c(_ hex: UInt32) -> Color {
        let rgb = RGB(hex)
        return inverted ? rgb.hueInverted.color : rgb.color
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                TrafficLights()
                Spacer()
                Text("notes.txt").font(.system(size: 11, weight: .semibold)).foregroundStyle(c(0x6B6B6B))
                Spacer()
                Color.clear.frame(width: 44, height: 1)
            }
            .padding(.horizontal, 12).frame(height: 30)
            .background(c(0xECE8E1))

            VStack(alignment: .leading, spacing: 10) {
                Text("Release checklist").font(.system(size: 16, weight: .bold)).foregroundStyle(c(0x1C1C1C))
                ForEach([0.95, 0.8, 0.88], id: \.self) { w in
                    RoundedRectangle(cornerRadius: 3).fill(c(0xC9C4BC)).frame(width: 220 * w, height: 7)
                }
                HStack(spacing: 8) {
                    pill("failed", 0xE5484D)
                    pill("passing", 0x30A46C)
                    pill("pending", 0xF5A524)
                }
                Text("docs.example.com/guide")
                    .font(.system(size: 12)).underline().foregroundStyle(c(0x2F6FEB))
                HStack {
                    Spacer()
                    Text("Ship it").font(.system(size: 12, weight: .semibold)).foregroundStyle(c(0xFFFFFF))
                        .padding(.horizontal, 14).padding(.vertical, 6)
                        .background(c(0x2F6FEB), in: RoundedRectangle(cornerRadius: 6))
                }
            }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(c(0xFBF8F3))
        }
        .frame(width: 290)
        .clipShape(RoundedRectangle(cornerRadius: 11, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 11, style: .continuous).strokeBorder(.white.opacity(0.15)))
        .shadow(color: .black.opacity(0.5), radius: 24, y: 12)
        .overlay(alignment: .bottomTrailing) {
            Text(inverted ? "◐ HueInvert on" : "○ original")
                .font(Lofi.mono(11, .medium)).foregroundStyle(Lofi.cream)
                .padding(.horizontal, 10).padding(.vertical, 5)
                .background(.ultraThinMaterial, in: Capsule())
                .offset(x: 14, y: 14)
        }
        .animation(.easeInOut(duration: 0.6), value: inverted)
        .onReceive(timer) { _ in inverted.toggle() }
    }

    private func pill(_ text: String, _ hex: UInt32) -> some View {
        Text(text).font(.system(size: 10.5, weight: .semibold)).foregroundStyle(c(0xFFFFFF))
            .padding(.horizontal, 8).padding(.vertical, 3)
            .background(c(hex), in: Capsule())
    }
}

// MARK: - Step 2: privacy

private struct PrivacyStep: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            Text("// privacy.md").font(Lofi.mono(13)).foregroundStyle(Lofi.mint)
            Text("zero data. zero network.")
                .font(Lofi.mono(28, .bold)).foregroundStyle(Lofi.cream)
            Text("HueInvert asks for **Screen Recording** because that's how macOS works: it's the only way an app is allowed to *see* another app's window. Here's what actually happens with those pixels:")
                .font(.system(size: 13.5)).foregroundStyle(Lofi.cream.opacity(0.8))
                .fixedSize(horizontal: false, vertical: true)

            LazyVGrid(columns: [GridItem(.flexible(), spacing: 14), GridItem(.flexible(), spacing: 14)], spacing: 14) {
                fact("wifi.slash", Lofi.mint, "No network code", "Nothing can be sent anywhere. There's no networking in the app at all.")
                fact("internaldrive", Lofi.peach, "Nothing saved", "Frames live in GPU memory for a few milliseconds, then vanish.")
                fact("macwindow", Lofi.lilac, "Only your pick", "Captures just the window you press ctrl + I on, never the whole screen.")
                fact("chevron.left.forwardslash.chevron.right", Lofi.pink, "Open source", "A small Swift codebase. Read every line on GitHub.")
            }
        }
    }

    private func fact(_ symbol: String, _ tint: Color, _ title: String, _ body: String) -> some View {
        GlassCard {
            HStack(alignment: .top, spacing: 12) {
                Image(systemName: symbol)
                    .font(.system(size: 18, weight: .semibold)).foregroundStyle(tint)
                    .frame(width: 34, height: 34)
                    .background(tint.opacity(0.15), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                VStack(alignment: .leading, spacing: 3) {
                    Text(title).font(Lofi.mono(13.5, .semibold)).foregroundStyle(Lofi.cream)
                    Text(body).font(.system(size: 12)).foregroundStyle(Lofi.dim)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 0)
            }
        }
    }
}

// MARK: - Step 3: permission

private struct PermissionStep: View {
    @ObservedObject var model: OnboardingModel
    @State private var showTroubleshoot = false
    /// Notices the switch being flipped while the guide is open (some macOS versions apply it
    /// without a relaunch).
    private let poll = Timer.publish(every: 1.5, on: .main, in: .common).autoconnect()

    var body: some View {
        HStack(alignment: .top, spacing: 26) {
            VStack(alignment: .leading, spacing: 12) {
                Text("// permissions").font(Lofi.mono(13)).foregroundStyle(Lofi.mint)
                Text(model.permissionGranted ? "you're all set." : "one switch to flip.")
                    .font(Lofi.mono(28, .bold)).foregroundStyle(Lofi.cream)

                statusPill

                if model.permissionGranted {
                    Text("Screen Recording is on for this copy of HueInvert. Continue to try it out.")
                        .font(.system(size: 13.5)).foregroundStyle(Lofi.cream.opacity(0.8))
                } else {
                    VStack(alignment: .leading, spacing: 10) {
                        stepRow(1, "Open System Settings below.")
                        stepRow(2, "Turn on **HueInvert** in the list.")
                        stepRow(3, "Hit **Relaunch**. macOS applies it after a restart.")
                    }
                    Text("Only Screen Recording is needed. HueInvert doesn't use Accessibility.")
                        .font(.system(size: 11.5)).foregroundStyle(Lofi.dim)

                    HStack(spacing: 10) {
                        Button {
                            ScreenPermission.request()
                            ScreenPermission.openSettings()
                            model.askedForPermission = true
                        } label: {
                            Label("Open System Settings", systemImage: "gearshape.fill")
                        }
                        .controlSize(.large)
                        .buttonStyle(.borderedProminent).tint(Lofi.lilac.opacity(0.85))

                        Button {
                            ScreenPermission.relaunch()
                        } label: {
                            Label("Relaunch", systemImage: "arrow.clockwise")
                        }
                        .controlSize(.large)
                    }
                    .padding(.top, 4)

                    troubleshoot
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            SettingsMock(on: model.permissionGranted)
                .padding(.top, 40)
        }
        .onReceive(poll) { _ in
            guard !model.permissionGranted, ScreenPermission.isGranted else { return }
            withAnimation(.spring) { model.permissionGranted = true }
        }
    }

    private var statusPill: some View {
        HStack(spacing: 8) {
            Circle().fill(model.permissionGranted ? Lofi.mint : Lofi.peach).frame(width: 8, height: 8)
                .shadow(color: model.permissionGranted ? Lofi.mint : Lofi.peach, radius: 4)
            Text(model.permissionGranted ? "screen recording: granted" : "screen recording: not granted yet")
                .font(Lofi.mono(12, .medium)).foregroundStyle(Lofi.cream)
        }
        .padding(.horizontal, 12).padding(.vertical, 6)
        .background(Color.black.opacity(0.3), in: Capsule())
        .overlay(Capsule().strokeBorder(.white.opacity(0.1)))
    }

    private var troubleshoot: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button {
                withAnimation { showTroubleshoot.toggle() }
            } label: {
                Label("Switch is already on but it still doesn't work?",
                      systemImage: showTroubleshoot ? "chevron.down" : "chevron.right")
                    .font(.system(size: 12, weight: .medium))
            }
            .buttonStyle(.plain).foregroundStyle(Lofi.pink)

            if showTroubleshoot {
                VStack(alignment: .leading, spacing: 8) {
                    Text("That switch probably belongs to an older copy or build of HueInvert. Reset clears every HueInvert entry, relaunches, and asks fresh, so you get one clean switch.")
                        .font(.system(size: 12)).foregroundStyle(Lofi.dim)
                        .fixedSize(horizontal: false, vertical: true)
                    Button {
                        ScreenPermission.reset()
                        ScreenPermission.relaunch()
                    } label: {
                        Label("Reset permission & relaunch", systemImage: "arrow.counterclockwise.circle")
                    }
                }
                .transition(.opacity)
            }
        }
        .padding(.top, 6)
    }

    private func stepRow(_ n: Int, _ text: LocalizedStringKey) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Text("\(n)").font(Lofi.mono(11, .bold)).foregroundStyle(Lofi.ink)
                .frame(width: 20, height: 20).background(Lofi.pink, in: Circle())
            Text(text).font(.system(size: 13)).foregroundStyle(Lofi.cream.opacity(0.88))
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

/// A miniature System Settings pane showing where the switch lives.
private struct SettingsMock: View {
    let on: Bool
    @State private var pulse = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                TrafficLights()
                Image(systemName: "chevron.left").font(.system(size: 11, weight: .semibold)).foregroundStyle(.secondary)
                    .padding(.leading, 8)
                Text("Screen & System Audio Recording").font(.system(size: 12, weight: .semibold))
                    .lineLimit(1)
            }
            .padding(.horizontal, 12).frame(height: 34)

            VStack(spacing: 0) {
                row(icon: AnyView(Image(systemName: "terminal.fill").foregroundStyle(.white)
                                    .frame(width: 22, height: 22).background(Color.gray, in: RoundedRectangle(cornerRadius: 5))),
                    name: "Terminal", isOn: .constant(false), highlight: false)
                Divider().opacity(0.4)
                row(icon: AnyView(Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 24, height: 24)),
                    name: "HueInvert", isOn: .constant(on), highlight: true)
            }
            .background(Color.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            .padding(12)
        }
        .frame(width: 270)
        .background(Color(hex: 0x1E1E22).opacity(0.92), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(.white.opacity(0.14)))
        .shadow(color: .black.opacity(0.5), radius: 22, y: 10)
    }

    private func row(icon: AnyView, name: String, isOn: Binding<Bool>, highlight: Bool) -> some View {
        HStack(spacing: 10) {
            icon
            Text(name).font(.system(size: 12.5))
            Spacer()
            Toggle("", isOn: isOn).toggleStyle(.switch).labelsHidden().controlSize(.small).allowsHitTesting(false)
        }
        .padding(.horizontal, 10).padding(.vertical, 8)
        .background(
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .strokeBorder(Lofi.hotPink.opacity(highlight && !on ? (pulse ? 0.9 : 0.25) : 0), lineWidth: 2)
        )
        .onAppear {
            if highlight {
                withAnimation(.easeInOut(duration: 1.1).repeatForever(autoreverses: true)) { pulse = true }
            }
        }
    }
}

// MARK: - Step 4: try it

private struct TryItStep: View {
    @ObservedObject var model: OnboardingModel

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("// try it").font(Lofi.mono(13)).foregroundStyle(Lofi.mint)
            Text("one key. any window.")
                .font(Lofi.mono(28, .bold)).foregroundStyle(Lofi.cream)

            HStack(spacing: 30) {
                HStack(spacing: 10) {
                    Keycap(label: "⌃ ctrl", wide: true)
                    Text("+").font(Lofi.mono(20, .bold)).foregroundStyle(Lofi.dim)
                    Keycap(label: "I")
                }

                VStack(alignment: .leading, spacing: 7) {
                    Text("1. click any bright window (not this one)")
                    Text("2. press ctrl + I. lights out, colours stay.")
                    Text("3. press it again to bring it back")
                }
                .font(Lofi.mono(12.5)).foregroundStyle(Lofi.cream.opacity(0.85))
            }

            GlassCard {
                HStack(spacing: 12) {
                    if model.invertedOnce {
                        Image(systemName: "checkmark.seal.fill").font(.system(size: 22)).foregroundStyle(Lofi.mint)
                        Text("nice. that's the vibe ☾").font(Lofi.mono(14, .semibold)).foregroundStyle(Lofi.cream)
                    } else {
                        ProgressView().controlSize(.small)
                        Text("waiting for your first ctrl + I…").font(Lofi.mono(13)).foregroundStyle(Lofi.dim)
                    }
                    Spacer()
                }
            }

            GlassCard {
                HStack {
                    Image(systemName: "power").foregroundStyle(Lofi.peach)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Launch at login").font(.system(size: 13, weight: .semibold))
                        Text("Keep ◐ in your menu bar after restarts.").font(.system(size: 11.5)).foregroundStyle(Lofi.dim)
                    }
                    Spacer()
                    Toggle("", isOn: Binding(
                        get: { model.launchAtLogin },
                        set: { LoginItem.set($0); model.launchAtLogin = LoginItem.isEnabled }
                    ))
                    .toggleStyle(.switch).labelsHidden().tint(Lofi.hotPink)
                }
            }

            Text("tip: everything lives in the ◐ menu bar icon. reopen this guide from there anytime.")
                .font(Lofi.mono(11)).foregroundStyle(Lofi.dim)
        }
    }
}
