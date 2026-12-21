import Combine
import SwiftUI

struct RootView: View {
    @Environment(AppSettings.self) private var settings
    @Environment(Store.self) private var store
    @Environment(SoundPlayer.self) private var sounds
    @Environment(PermissionsModel.self) private var permissions
    @Environment(NavigationModel.self) private var navigation

    var body: some View {
        ZStack(alignment: .bottom) {
            Group {
                if settings.onboardingComplete {
                    ShellView()
                        .transition(.opacity)
                } else {
                    OnboardingView()
                        .transition(.opacity)
                }
            }
            .animation(MotionTok.enter, value: settings.onboardingComplete)

            if let toast = store.toast {
                ToastView(toast: toast) {
                    withAnimation(MotionTok.enter) { store.undoDelete() }
                    sounds.play(.success, announce: true)
                }
                .padding(.leading, settings.onboardingComplete ? 168 : 0)
                .zIndex(20)
            }
        }
        .frame(minWidth: 760, minHeight: 520)
        .background(Surface.canvas)
        .onReceive(NotificationCenter.default.publisher(for: .superflowNavigate)) { note in
            guard let raw = note.object as? String,
                  let screen = NavigationModel.Screen(rawValue: raw) else { return }
            navigation.select(screen)
        }
        .onReceive(NotificationCenter.default.publisher(for: .superflowFocusSearch)) { _ in
            navigation.focusSearch()
        }
    }
}

struct ShellView: View {
    @Environment(NavigationModel.self) private var navigation
    @Environment(SoundPlayer.self) private var sounds

    var body: some View {
        HStack(spacing: 0) {
            Sidebar()
            ZStack {
                switch navigation.screen {
                case .dashboard:
                    DashboardView()
                        .transition(.opacity)
                case .history:
                    HistoryView()
                        .transition(.opacity)
                case .settings:
                    SettingsView()
                        .transition(.opacity)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .animation(MotionTok.hover, value: navigation.screen)
        }
        .background(Surface.canvas)
    }
}

struct Sidebar: View {
    @Environment(NavigationModel.self) private var navigation
    @Environment(PermissionsModel.self) private var permissions
    @Environment(AppSettings.self) private var settings
    @Environment(SoundPlayer.self) private var sounds

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                BrandMark()
                Text("Superflow")
                    .font(.app(13, .medium))
                    .foregroundStyle(Ink.primary)
                Spacer(minLength: 0)
            }
            .padding(.leading, 18)
            .padding(.trailing, 12)
            .frame(height: 52, alignment: .bottom)
            .padding(.bottom, 10)

            VStack(spacing: 3) {
                ForEach(NavigationModel.Screen.allCases) { screen in
                    SidebarItem(screen: screen)
                }
            }
            .padding(.horizontal, 10)
            .padding(.top, 12)

            Spacer()

            VStack(alignment: .leading, spacing: 7) {
                HStack(spacing: 6) {
                    StatusDot(color: micColor)
                    Text(micLabel)
                        .font(Type.caption)
                        .foregroundStyle(Ink.secondary)
                }
                Text("\(hotkeyLabel) to dictate")
                    .font(Type.caption)
                    .foregroundStyle(Ink.tertiary)
                Text("Version 1.0")
                    .font(Type.caption)
                    .foregroundStyle(Ink.tertiary.opacity(0.7))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 18)
            .padding(.bottom, 18)
        }
        .frame(width: 168)
        .background(Surface.canvas)
    }

    private var micColor: Color {
        switch permissions.microphone {
        case .granted: Accent.blue650
        case .denied: Ink.danger
        case .notDetermined: Ink.tertiary
        }
    }

    private var micLabel: String {
        switch permissions.microphone {
        case .granted: "Ready"
        case .denied: "Mic blocked"
        case .notDetermined: "Mic not set"
        }
    }

    private var hotkeyLabel: String {
        settings.hotkey == "fn" ? "Fn" : settings.hotkey.uppercased()
    }
}

private struct SidebarItem: View {
    let screen: NavigationModel.Screen
    @Environment(NavigationModel.self) private var navigation
    @Environment(SoundPlayer.self) private var sounds
    @State private var hover = false

    var body: some View {
        let selected = navigation.screen == screen
        Button {
            sounds.play(.press, announce: false)
            navigation.select(screen)
        } label: {
            HStack(spacing: 9) {
                PixelIcon(screen.glyph, size: 20, tint: selected ? Ink.primary : Ink.secondary)
                Text(screen.title)
                    .font(.app(13, selected ? .medium : .regular))
                    .foregroundStyle(selected ? Ink.primary : Ink.secondary)
                Spacer(minLength: 0)
                if selected {
                    Rectangle()
                        .fill(Accent.blue650)
                        .frame(width: 3, height: 3)
                }
            }
            .padding(.horizontal, 9)
            .frame(height: 32)
            .background(
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .fill(selected || hover ? Lit.raise.style(Surface.control) : AnyShapeStyle(Color.clear))
            )
            .contentShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
        }
        .buttonStyle(.plain)
        .onHover { hovering in
            hover = hovering
        }
        .pointerCursor()
        .accessibilityLabel(screen.title)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

private struct BrandMark: View {
    var body: some View {
        Canvas { context, _ in
            let cells: [(Int, Int)] = [(0, 1), (1, 1), (1, 0), (2, 0), (2, 1), (3, 1), (3, 2), (2, 2), (1, 2), (1, 3), (2, 3), (3, 3)]
            for (x, y) in cells {
                let rect = CGRect(x: CGFloat(x) * 3, y: CGFloat(y) * 3, width: 3, height: 3)
                context.fill(Path(rect), with: .color(Accent.blue650))
            }
        }
        .frame(width: 12, height: 12)
        .accessibilityHidden(true)
    }
}
