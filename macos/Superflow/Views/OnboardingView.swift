import Combine
import SwiftUI

struct OnboardingView: View {
    @Environment(AppSettings.self) private var settings
    @Environment(PermissionsModel.self) private var permissions
    @Environment(SoundPlayer.self) private var sounds

    @State private var step = 0
    @State private var progress: [String: Double] = Dictionary(uniqueKeysWithValues: ModelsCatalog.all.map { ($0.id, 0) })
    @State private var downloadTask: Task<Void, Never>?
    @State private var announced = false

    private let steps = 4

    var body: some View {
        GeometryReader { proxy in
            HStack(spacing: 0) {
                MetalCanvas(mode: .dither)
                    .frame(width: max(280, proxy.size.width * 0.42))
                    .clipped()
                    .overlay(alignment: .bottomLeading) {
                        Text("SUPERFLOW")
                            .font(.app(10, .medium))
                            .tracking(2)
                            .foregroundStyle(Ink.primary.opacity(0.55))
                            .padding(20)
                    }

                rightPane
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Surface.canvas)
            }
        }
        .background(Surface.canvas)
        .onChange(of: step) { _, value in
            if value == 2 { startDownloads() }
            if value == 3 { sounds.play(.success) }
        }
        .onDisappear { downloadTask?.cancel() }
        .onReceive(Timer.publish(every: 1, on: .main, in: .common).autoconnect()) { _ in
            if step == 1 { permissions.refresh() }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            if step == 1 { permissions.refresh() }
        }
    }

    private var rightPane: some View {
        VStack(spacing: 0) {
            topBar
            ScrollView {
                content
                    .padding(.horizontal, 40)
                    .padding(.top, 28)
                    .padding(.bottom, 24)
                    .frame(maxWidth: 520, alignment: .leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .scrollIndicators(.hidden)
            footer
        }
    }

    private var topBar: some View {
        HStack(spacing: 6) {
            ForEach(0..<steps, id: \.self) { index in
                RoundedRectangle(cornerRadius: 4, style: .continuous)
                    .fill(index <= step ? Accent.blue650 : Surface.control)
                    .frame(width: 28, height: 8)
            }
            Spacer()
            if step > 0 && step < 3 {
                Button("Back") {
                    sounds.play(.press, announce: false)
                    step -= 1
                }
                .buttonStyle(SmallPillButton(tint: Ink.secondary))
                .pointerCursor()
            } else {
                Text("\(step + 1) of \(steps)")
                    .font(Type.caption)
                    .monospacedDigit()
                    .foregroundStyle(Ink.tertiary)
            }
        }
        .padding(.horizontal, 40)
        .padding(.top, 40)
    }

    @ViewBuilder private var content: some View {
        switch step {
        case 0: welcome
        case 1: permissionStep
        case 2: modelsStep
        default: doneStep
        }
    }

    private var welcome: some View {
        VStack(alignment: .leading, spacing: 18) {
            GroupLabel(text: "Welcome")
            Text("Dictate anywhere.\nKeep every word.")
                .font(.app(30, .medium))
                .foregroundStyle(Ink.primary)
                .lineSpacing(4)
            Text("Superflow turns your voice into text in whatever app you are using. Audio stays on this Mac, and the window stays out of your way.")
                .font(Type.body)
                .foregroundStyle(Ink.secondary)
                .lineSpacing(3)
                .fixedSize(horizontal: false, vertical: true)
            VStack(alignment: .leading, spacing: 12) {
                benefit(.mic, "Hold the hotkey, speak, release.")
                benefit(.check, "Clean transcripts with S1 Mini.")
                benefit(.clock, "History grouped by day, searchable in one keystroke.")
            }
            .padding(.top, 6)
        }
    }

    private func benefit(_ glyph: PixelGlyph, _ text: String) -> some View {
        HStack(spacing: 10) {
            PixelIcon(glyph, size: 20, tint: Accent.blue650)
                .frame(width: 20)
            Text(text)
                .font(Type.dense)
                .foregroundStyle(Ink.secondary)
        }
    }

    private var permissionStep: some View {
        VStack(alignment: .leading, spacing: 16) {
            GroupLabel(text: "Permissions")
            Text("Give Superflow access")
                .font(.app(26, .medium))
                .foregroundStyle(Ink.primary)
            Text("macOS asks once for each capability. You can change any of these later in Settings.")
                .font(Type.body)
                .foregroundStyle(Ink.secondary)
                .fixedSize(horizontal: false, vertical: true)
            VStack(spacing: 2) {
                ForEach(permissions.onboardingPermissions) { kind in
                    permissionRow(kind)
                }
            }
            .padding(.top, 6)
        }
    }

    private func permissionRow(_ kind: PermissionsModel.Kind) -> some View {
        let status = permissions.status(kind)
        return HStack(spacing: 10) {
            StatusDot(color: status == .granted ? Accent.blue650 : (status == .denied ? Ink.danger : Ink.tertiary))
            VStack(alignment: .leading, spacing: 2) {
                Text(kind.title)
                    .font(Type.dense)
                    .foregroundStyle(Ink.primary)
                Text(kind.detail)
                    .font(Type.caption)
                    .foregroundStyle(Ink.tertiary)
                    .lineLimit(2)
            }
            Spacer(minLength: 8)
            Text(status.label)
                .font(Type.caption)
                .foregroundStyle(Ink.secondary)
            Button(status == .granted ? "Settings" : "Grant") {
                if status == .granted {
                    permissions.openSettings(kind)
                } else {
                    Task {
                        await permissions.request(kind)
                        if permissions.status(kind) != .granted {
                            permissions.openSettings(kind)
                        }
                    }
                }
            }
            .buttonStyle(SmallPillButton(tint: status == .granted ? Ink.secondary : Ink.primary))
            .pointerCursor()
        }
        .padding(.horizontal, 12)
        .frame(height: 54)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous)
            .fill(Lit.raise.style(Surface.card)))
    }

    private var modelsStep: some View {
        VStack(alignment: .leading, spacing: 16) {
            GroupLabel(text: "Models")
            Text("Installing the local models")
                .font(.app(26, .medium))
                .foregroundStyle(Ink.primary)
            Text("Everything runs on this Mac. The models download once and start with the app.")
                .font(Type.body)
                .foregroundStyle(Ink.secondary)
                .fixedSize(horizontal: false, vertical: true)
            VStack(spacing: 2) {
                ForEach(ModelsCatalog.all) { model in
                    modelRow(model)
                }
            }
            .padding(.top, 4)
        }
    }

    private func modelRow(_ model: ModelInfo) -> some View {
        let value = progress[model.id] ?? 0
        let installed = value >= 1
        return VStack(spacing: 0) {
            HStack(spacing: 12) {
                ModelLogo(kind: model.kind, size: 34)
                VStack(alignment: .leading, spacing: 2) {
                    Text(model.name)
                        .font(Type.dense)
                        .foregroundStyle(Ink.primary)
                    Text(installed ? "\(model.detail) · \(model.size)" : "Downloading \(Int(value * 100))%")
                        .font(Type.caption)
                        .monospacedDigit()
                        .foregroundStyle(Ink.tertiary)
                }
                Spacer(minLength: 8)
                Text(installed ? "Installed" : "Preparing")
                    .font(Type.caption)
                    .foregroundStyle(installed ? Ink.secondary : Ink.tertiary)
            }
            .padding(.horizontal, 12)
            .frame(height: 50)
            MetalCanvas(mode: .progress, progress: value)
                .frame(height: 8)
                .background(Capsule().fill(Lit.inset.style(Surface.recessed)))
                .clipShape(Capsule())
                .padding(.horizontal, 12)
                .padding(.bottom, 12)
                .accessibilityHidden(true)
        }
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous)
            .fill(Lit.raise.style(Surface.card)))
        .accessibilityElement(children: .combine)
        .accessibilityValue(installed ? "Installed" : "\(Int(value * 100)) percent")
    }

    private var doneStep: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 8) {
                StatusDot(color: Accent.blue650)
                GroupLabel(text: "Ready")
            }
            Text("You're all set")
                .font(.app(30, .medium))
                .foregroundStyle(Ink.primary)
            Text("Superflow is ready in the menu bar. Hold \(displayHotkey) and speak, then release to insert the transcript.")
                .font(Type.body)
                .foregroundStyle(Ink.secondary)
                .lineSpacing(3)
                .fixedSize(horizontal: false, vertical: true)
            VStack(spacing: 2) {
                summaryRow("Microphone", permissions.microphone == .granted ? "Granted" : "Not granted")
                summaryRow("Models", "\(ModelsCatalog.all.count) installed")
                summaryRow("Hotkey", displayHotkey)
            }
            .padding(.top, 4)
        }
    }

    private func summaryRow(_ title: String, _ value: String) -> some View {
        HStack {
            Text(title)
                .font(Type.dense)
                .foregroundStyle(Ink.primary)
            Spacer()
            Text(value)
                .font(Type.caption)
                .foregroundStyle(Ink.secondary)
        }
        .padding(.horizontal, 12)
        .frame(height: 42)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous)
            .fill(Lit.raise.style(Surface.card)))
    }

    private var displaysInstalled: Bool {
        ModelsCatalog.all.allSatisfy { (progress[$0.id] ?? 0) >= 1 }
    }

    private var footer: some View {
        HStack(spacing: 10) {
            if step == 0 {
                Text("No account. No cloud.")
                    .font(Type.caption)
                    .foregroundStyle(Ink.tertiary)
            }
            Spacer()
            if step == 2 && !displaysInstalled {
                Text("Finishing downloads")
                    .font(Type.caption)
                    .foregroundStyle(Ink.tertiary)
            }
            Button(action: advance) {
                Text(step == 3 ? "Start dictating" : "Continue")
            }
            .buttonStyle(PillButton(kind: .primary))
            .disabled(step == 2 && !displaysInstalled)
            .keyboardShortcut(.defaultAction)
            .pointerCursor(step != 2 || displaysInstalled)
        }
        .padding(.horizontal, 40)
        .padding(.top, 12)
        .padding(.bottom, 28)
    }

    private var displayHotkey: String {
        settings.hotkey == "fn" ? "Fn" : settings.hotkey.uppercased()
    }

    private func advance() {
        switch step {
        case 0, 1:
            sounds.play(.press)
            step += 1
        case 2:
            guard displaysInstalled else { return }
            sounds.play(.success)
            step = 3
        default:
            settings.onboardingComplete = true
            sounds.play(.success)
        }
    }

    private func startDownloads() {
        downloadTask?.cancel()
        announced = false
        downloadTask = Task { @MainActor in
            for index in ModelsCatalog.all.indices {
                progress[ModelsCatalog.all[index].id] = 0
            }
            try? await Task.sleep(for: .milliseconds(350))
            for tick in 1...80 {
                try? await Task.sleep(for: .milliseconds(35))
                guard !Task.isCancelled else { return }
                for (index, model) in ModelsCatalog.all.enumerated() {
                    let span = 56.0 + Double(index) * 8.0
                    let value = min(1, max(0, (Double(tick) - Double(index) * 3.0) / span))
                    progress[model.id] = value
                }
                if !announced && ModelsCatalog.all.allSatisfy({ (progress[$0.id] ?? 0) >= 1 }) {
                    announced = true
                    sounds.play(.success)
                }
            }
        }
    }
}
