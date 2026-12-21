import AVFoundation
import Combine
import SwiftUI

struct SettingsView: View {
    @Environment(AppSettings.self) private var settings
    @Environment(PermissionsModel.self) private var permissions
    @Environment(SoundPlayer.self) private var sounds
    @Environment(Store.self) private var store

    var body: some View {
        @Bindable var settings = settings
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                PageHeader(title: "Settings", subtitle: "Dictation, audio, models and access.")

                SettingsGroup(title: "Dictation") {
                    SettingsRow(title: "Hotkey", detail: "Hold to dictate in any app") {
                        HotkeyField(hotkey: $settings.hotkey)
                    }
                    SettingsRow(title: "Input device", detail: "Microphone used for dictation") {
                        Dropdown(selection: $settings.inputDevice,
                                 options: deviceOptions,
                                 title: { $0 },
                                 width: 220)
                    }
                    SettingsRow(title: "Maximum length", detail: "A dictation stops at this limit") {
                        AppStepper(value: $settings.maxLengthMinutes,
                                   range: 1...30,
                                   suffix: "min",
                                   label: "Maximum length")
                    }
                }

                SettingsGroup(title: "Audio") {
                    SettingsRow(title: "Interface sounds") {
                        HStack(spacing: 10) {
                            SoundPulse()
                            AppToggle(isOn: $settings.soundsEnabled, label: "Interface sounds")
                        }
                    }
                    LiquidSlider(value: $settings.volume,
                                 range: 0...1,
                                 step: 0.01,
                                 label: "Interface volume")
                        .padding(.horizontal, 14)
                        .background(RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .fill(Lit.raise.style(Surface.card)))
                    LiquidSlider(value: $settings.inputGain,
                                 range: 0...12,
                                 step: 0.5,
                                 label: "Input gain",
                                 percent: false,
                                 tickSound: true)
                        .padding(.horizontal, 14)
                        .background(RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .fill(Lit.raise.style(Surface.card)))
                    SettingsRow(title: "Preview", detail: "Each cue has a matching VoiceOver announcement") {
                        HStack(spacing: 6) {
                            preview("Toggle", cue: .toggleOn)
                            preview("Success", cue: .success)
                            preview("Error", cue: .error)
                            preview("Record", cue: .recordStart)
                        }
                    }
                }

                SettingsGroup(title: "Models") {
                    ForEach(ModelsCatalog.all) { model in
                        ModelSettingsRow(model: model)
                    }
                }

                SettingsGroup(title: "Permissions") {
                    ForEach(PermissionsModel.Kind.allCases) { kind in
                        permissionRow(kind)
                    }
                }

                SettingsGroup(title: "Data") {
                    SettingsRow(title: "Keep dictations", detail: "Older dictations are removed automatically") {
                        AppStepper(value: $settings.retentionDays,
                                   range: 1...365,
                                   suffix: "days",
                                   label: "Keep dictations")
                    }
                    SettingsRow(title: "Library", detail: "\(store.dictations.count) dictations on this Mac") {
                        Text("\(store.totalWords.formatted()) words")
                            .font(.app(12, .medium))
                            .monospacedDigit()
                            .foregroundStyle(Ink.secondary)
                    }
                }

                SettingsGroup(title: "About") {
                    SettingsRow(title: "Superflow", detail: "Version \(version) · Build \(build)") {
                        Text("Local first")
                            .font(Type.caption)
                            .foregroundStyle(Ink.tertiary)
                    }
                    SettingsRow(title: "Privacy", detail: "Audio and transcripts stay on this Mac.") {
                        Button("Replay onboarding") {
                            sounds.play(.press, announce: false)
                            settings.onboardingComplete = false
                        }
                        .buttonStyle(SmallPillButton(tint: Ink.secondary))
                        .pointerCursor()
                    }
                }

                Text("Superflow 1.0 · Native macOS")
                    .font(Type.caption)
                    .foregroundStyle(Ink.tertiary)
                    .padding(.bottom, 20)
            }
            .padding(.horizontal, 28)
            .padding(.top, 34)
            .frame(maxWidth: 680, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .scrollIndicators(.hidden)
        .background(Surface.canvas)
        .onReceive(Timer.publish(every: 1, on: .main, in: .common).autoconnect()) { _ in
            permissions.refresh()
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            permissions.refresh()
        }
        .onAppear { permissions.refresh() }
    }

    private var version: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0"
    }

    private var build: String {
        Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "1"
    }

    private var deviceOptions: [String] {
        let devices = AVCaptureDevice.DiscoverySession(deviceTypes: [.microphone],
                                                       mediaType: .audio,
                                                       position: .unspecified).devices
        var names = devices.map(\.localizedName)
        if !names.contains(settings.inputDevice) { names.insert(settings.inputDevice, at: 0) }
        return names
    }

    private func preview(_ title: String, cue: SoundPlayer.Cue) -> some View {
        Button(title) {
            sounds.play(cue)
        }
        .buttonStyle(SmallPillButton(tint: Ink.secondary))
        .pointerCursor()
    }

    private func permissionRow(_ kind: PermissionsModel.Kind) -> some View {
        let status = permissions.status(kind)
        return SettingsRow(title: kind.title, detail: kind.detail) {
            HStack(spacing: 10) {
                HStack(spacing: 6) {
                    StatusDot(color: dotColor(status))
                    Text(status.label)
                        .font(Type.caption)
                        .foregroundStyle(Ink.secondary)
                }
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
        }
    }

    private func dotColor(_ status: PermissionsModel.Status) -> Color {
        switch status {
        case .granted: Accent.blue650
        case .denied: Ink.danger
        case .notDetermined: Ink.tertiary
        }
    }
}

private struct ModelSettingsRow: View {
    let model: ModelInfo
    @State private var installing = false
    @State private var progress: Double = 1
    @State private var task: Task<Void, Never>?

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                ModelLogo(kind: model.kind, size: 34)
                VStack(alignment: .leading, spacing: 2) {
                    Text(model.name)
                        .font(Type.dense)
                        .foregroundStyle(Ink.primary)
                    Text("\(model.detail) · \(model.size)")
                        .font(Type.caption)
                        .foregroundStyle(Ink.tertiary)
                }
                Spacer(minLength: 12)
                HStack(spacing: 5) {
                    StatusDot(color: installing ? Accent.blue650 : Ink.success)
                    Text(installing ? "Installing" : "Installed")
                        .font(Type.caption)
                        .foregroundStyle(Ink.secondary)
                }
                Button(installing ? "Working" : "Reinstall") {
                    install()
                }
                .buttonStyle(SmallPillButton(tint: Ink.secondary))
                .disabled(installing)
                .pointerCursor()
            }
            .padding(.horizontal, 14)
            .frame(height: 50)

            if installing {
                MetalCanvas(mode: .progress, progress: progress)
                    .frame(height: 8)
                    .background(Capsule().fill(Lit.inset.style(Surface.recessed)))
                    .clipShape(Capsule())
                    .padding(.horizontal, 14)
                    .padding(.bottom, 12)
            }
        }
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous)
            .fill(Lit.raise.style(Surface.card)))
        .onDisappear { task?.cancel() }
    }

    private func install() {
        task?.cancel()
        installing = true
        progress = 0
        task = Task { @MainActor in
            for step in 1...70 {
                try? await Task.sleep(for: .milliseconds(30))
                guard !Task.isCancelled else { return }
                progress = Double(step) / 70
            }
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
            installing = false
        }
    }
}
