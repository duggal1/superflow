import AppKit
import SwiftUI

struct SettingsGroup<Content: View>: View {
    let title: String
    @ViewBuilder var content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            GroupLabel(text: title)
            VStack(spacing: 2) { content() }
        }
    }
}

struct SettingsRow<Content: View>: View {
    let title: String
    var detail: String?
    var height: CGFloat = 46
    @ViewBuilder var content: () -> Content

    var body: some View {
        HStack(spacing: 16) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(Type.dense)
                    .foregroundStyle(Ink.primary)
                if let detail {
                    Text(detail)
                        .font(Type.caption)
                        .foregroundStyle(Ink.tertiary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: 12)
            content()
        }
        .padding(.horizontal, 14)
        .frame(minHeight: height)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous)
            .fill(Lit.raise.style(Surface.card)))
    }
}

struct AppToggle: View {
    @Binding var isOn: Bool
    var label: String
    @Environment(SoundPlayer.self) private var sounds
    @State private var hover = false

    var body: some View {
        Button {
            isOn.toggle()
            sounds.play(isOn ? .toggleOn : .toggleOff)
        } label: {
            ZStack(alignment: .leading) {
                Capsule()
                    .fill(isOn ? Lit.accent.style(Accent.blue650) : Lit.inset.style(Surface.recessed))
                    .frame(width: 34, height: 20)
                RoundedRectangle(cornerRadius: 5, style: .continuous)
                    .fill(Lit.raise.style(isOn ? Ink.primary : (hover ? Ink.secondary : Ink.tertiary)))
                    .frame(width: 14, height: 14)
                    .padding(.horizontal, 3)
                    .offset(x: isOn ? 14 : 0)
            }
            .frame(width: 34, height: 20)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .animation(MotionTok.morph, value: isOn)
        .pointerCursor()
        .accessibilityLabel(label)
        .accessibilityValue(isOn ? "On" : "Off")
        .accessibilityAddTraits(.isButton)
    }
}

struct AppStepper: View {
    @Binding var value: Int
    let range: ClosedRange<Int>
    var suffix: String = ""
    var label: String = "Value"

    @Environment(SoundPlayer.self) private var sounds
    @State private var repeatTask: Task<Void, Never>?

    var body: some View {
        HStack(spacing: 1) {
            stepButton(.minus, delta: -1, label: "Decrease")
            HStack(spacing: 2) {
                Text("\(value)")
                    .font(.app(12, .medium))
                    .monospacedDigit()
                    .foregroundStyle(Ink.primary)
                Text(suffix)
                    .font(Type.caption)
                    .foregroundStyle(Ink.tertiary)
            }
            .frame(width: 48, height: 24)
            .background(Lit.inset.style(Surface.recessed))
            stepButton(.plus, delta: 1, label: "Increase")
        }
        .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue("\(value) \(suffix)")
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: adjust(1)
            case .decrement: adjust(-1)
            @unknown default: break
            }
        }
    }

    private func stepButton(_ glyph: PixelGlyph, delta: Int, label: String) -> some View {
        Button {
            adjust(delta)
        } label: {
            PixelIcon(glyph, size: 20, tint: Ink.secondary)
                .frame(width: 24, height: 24)
        }
        .buttonStyle(StepButtonStyle())
        .simultaneousGesture(
            LongPressGesture(minimumDuration: 0.35)
                .onEnded { _ in beginRepeat(delta: delta) }
        )
        .accessibilityLabel(label)
        .pointerCursor()
    }

    private func adjust(_ delta: Int) {
        let next = min(range.upperBound, max(range.lowerBound, value + delta))
        guard next != value else { return }
        value = next
        sounds.play(.sliderTick, announce: false)
    }

    private func beginRepeat(delta: Int) {
        repeatTask?.cancel()
        repeatTask = Task { @MainActor in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(80))
                guard !Task.isCancelled else { return }
                adjust(delta)
            }
        }
    }
}

private struct StepButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(configuration.isPressed ? Lit.press.style(Surface.controlHover) : Lit.raise.style(Surface.control))
            .contentShape(Rectangle())
    }
}

struct LiquidSlider: View {
    @Binding var value: Double
    var range: ClosedRange<Double>
    var step: Double
    var label: String
    var percent: Bool = true
    var tickSound = true

    @Environment(SoundPlayer.self) private var sounds
    @Environment(\.isEnabled) private var enabled
    @FocusState private var focused: Bool
    @State private var width: CGFloat = 1
    @State private var lastTenth = -1

    var body: some View {
        HStack(spacing: 12) {
            Text(label)
                .font(Type.dense)
                .foregroundStyle(Ink.primary)
                .frame(width: 108, alignment: .leading)

            GeometryReader { proxy in
                let trackWidth = proxy.size.width
                let lane = pixelLane(width: trackWidth)
                ZStack(alignment: .leading) {
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .fill(Lit.inset.style(Surface.recessed))
                        .frame(height: 20)
                    HStack(spacing: 1) {
                        ForEach(lane, id: \.self) { column in
                            Rectangle()
                                .fill(fillColor(column: column, count: lane.count))
                                .frame(width: 3, height: 4)
                        }
                    }
                    .padding(.leading, 5)
                    RoundedRectangle(cornerRadius: 2, style: .continuous)
                        .fill(Lit.raise.style(Color(hex: 0xA6C8FF)))
                        .frame(width: 10, height: 14)
                        .offset(x: markerOffset(width: trackWidth))
                }
                .frame(height: 20)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { drag in
                            set(from: drag.location.x, width: trackWidth)
                        }
                        .onEnded { drag in
                            set(from: drag.location.x, width: trackWidth)
                            sounds.play(.press, announce: false)
                        }
                )
                .onAppear { width = trackWidth }
            }
            .frame(height: 20)

            Text(readout)
                .font(.app(11, .medium))
                .monospacedDigit()
                .foregroundStyle(Ink.secondary)
                .frame(width: 44, alignment: .trailing)
        }
        .frame(height: 44)
        .contentShape(Rectangle())
        .focusable()
        .focusEffectDisabled()
        .focused($focused)
        .overlay {
            FocusRing(radius: 8, active: focused)
        }
        .onKeyPress(.leftArrow) { nudge(-1); return .handled }
        .onKeyPress(.rightArrow) { nudge(1); return .handled }
        .onKeyPress(.home) { setValue(range.lowerBound); return .handled }
        .onKeyPress(.end) { setValue(range.upperBound); return .handled }
        .opacity(enabled ? 1 : 0.45)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(readout)
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: nudge(1)
            case .decrement: nudge(-1)
            @unknown default: break
            }
        }
    }

    private var readout: String {
        percent ? "\(Int((normalized * 100).rounded()))%" : String(format: "%.2f", value)
    }

    private var normalized: Double {
        let span = range.upperBound - range.lowerBound
        guard span > 0 else { return 0 }
        return min(1, max(0, (value - range.lowerBound) / span))
    }

    private func pixelLane(width: CGFloat) -> [Int] {
        let usable = max(0, width - 10)
        let count = max(1, Int(usable / 4))
        return Array(0..<count)
    }

    private func fillColor(column: Int, count: Int) -> Color {
        let fraction = count <= 1 ? 1 : Double(column) / Double(count - 1)
        return fraction <= normalized ? Accent.blue650 : Surface.chartDim
    }

    private func markerOffset(width: CGFloat) -> CGFloat {
        max(0, (width - 10) * normalized)
    }

    private func set(from x: CGFloat, width: CGFloat) {
        guard width > 0 else { return }
        let fraction = min(1, max(0, x / width))
        let span = range.upperBound - range.lowerBound
        let raw = range.lowerBound + Double(fraction) * span
        let stepped = (raw / step).rounded() * step
        setValue(min(range.upperBound, max(range.lowerBound, stepped)))
    }

    private func nudge(_ direction: Int) {
        setValue(min(range.upperBound, max(range.lowerBound, value + Double(direction) * step)))
    }

    private func setValue(_ next: Double) {
        guard abs(next - value) > 0.0001 else { return }
        value = next
        if tickSound {
            let tenth = Int((normalized * 10).rounded())
            if tenth != lastTenth {
                lastTenth = tenth
                sounds.play(.sliderTick, announce: false)
            }
        }
    }
}

struct Dropdown<Option: Hashable>: View {
    @Binding var selection: Option
    let options: [Option]
    let title: (Option) -> String
    var width: CGFloat = 190

    @Environment(SoundPlayer.self) private var sounds
    @State private var open = false
    @State private var hover = false
    @State private var highlight = 0
    @State private var frame: CGRect = .zero
    @FocusState private var menuFocused: Bool
    @State private var monitor: Any?

    var body: some View {
        Button {
            open.toggle()
            sounds.play(.press, announce: false)
            if open {
                highlight = options.firstIndex(of: selection) ?? 0
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.02) { menuFocused = true }
            }
        } label: {
            HStack(spacing: 8) {
                Text(title(selection))
                    .font(Type.dense)
                    .foregroundStyle(Ink.primary)
                    .lineLimit(1)
                Spacer(minLength: 4)
                PixelIcon(.chevron, size: 20, tint: Ink.secondary)
                    .rotationEffect(.degrees(90))
            }
            .padding(.horizontal, 10)
            .frame(width: width, height: 28)
            .background(RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(Lit.raise.style(hover || open ? Surface.controlHover : Surface.control)))
            .contentShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .pointerCursor()
        .background {
            GeometryReader { proxy in
                Color.clear.preference(key: FrameKey.self, value: proxy.frame(in: .global))
            }
        }
        .onPreferenceChange(FrameKey.self) { frame = $0 }
        .overlay(alignment: .topLeading) {
            if open {
                VStack(spacing: 1) {
                    ForEach(Array(options.enumerated()), id: \.element) { index, option in
                        optionRow(option, index: index)
                    }
                }
                .padding(4)
                .frame(width: width)
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(Lit.raise.style(Surface.popover)))
                .offset(y: 31)
                .focusable()
                .focusEffectDisabled()
                .focused($menuFocused)
                .onKeyPress(.upArrow) { move(-1); return .handled }
                .onKeyPress(.downArrow) { move(1); return .handled }
                .onKeyPress(.home) { highlight = 0; return .handled }
                .onKeyPress(.end) { highlight = max(0, options.count - 1); return .handled }
                .onKeyPress(.return) { commit(highlight); return .handled }
                .onKeyPress(.escape) { close(); return .handled }
                .transition(.opacity)
                .zIndex(100)
            }
        }
        .zIndex(open ? 100 : 0)
        .onChange(of: open) { _, isOpen in
            if isOpen { installMonitor() } else { removeMonitor() }
        }
        .onDisappear { removeMonitor() }
        .accessibilityLabel("Choose option")
        .accessibilityValue(title(selection))
    }

    private func optionRow(_ option: Option, index: Int) -> some View {
        Button {
            commit(index)
        } label: {
            HStack(spacing: 8) {
                Text(title(option))
                    .font(Type.caption)
                    .foregroundStyle(Ink.primary)
                    .lineLimit(1)
                Spacer(minLength: 4)
                if option == selection {
                    Rectangle()
                        .fill(Accent.blue650)
                        .frame(width: 4, height: 4)
                }
            }
            .padding(.horizontal, 8)
            .frame(height: 26)
            .background(RoundedRectangle(cornerRadius: 6, style: .continuous)
                .fill(index == highlight ? Surface.controlHover : Color.clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .pointerCursor()
    }

    private func move(_ delta: Int) {
        guard !options.isEmpty else { return }
        highlight = min(options.count - 1, max(0, highlight + delta))
    }

    private func commit(_ index: Int) {
        guard options.indices.contains(index) else { close(); return }
        selection = options[index]
        sounds.play(.toggleOn, announce: false)
        close()
    }

    private func close() {
        open = false
        menuFocused = false
    }

    private func installMonitor() {
        removeMonitor()
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { event in
            let location = event.locationInWindow
            if let window = event.window {
                let top = CGPoint(x: location.x, y: window.frame.height - location.y)
                let menuHeight = CGFloat(options.count) * 27 + 8
                let menu = CGRect(x: frame.minX, y: frame.maxY + 2, width: width, height: menuHeight)
                if !frame.contains(top) && !menu.contains(top) {
                    close()
                }
            }
            return event
        }
    }

    private func removeMonitor() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}

private struct FrameKey: PreferenceKey {
    static var defaultValue: CGRect = .zero
    static func reduce(value: inout CGRect, nextValue: () -> CGRect) {
        value = nextValue()
    }
}

struct HotkeyField: View {
    @Binding var hotkey: String
    @Environment(SoundPlayer.self) private var sounds
    @State private var recording = false
    @State private var monitor: Any?

    var body: some View {
        Button {
            recording.toggle()
        } label: {
            HStack(spacing: 6) {
                if recording {
                    Rectangle()
                        .fill(Accent.blue650)
                        .frame(width: 4, height: 4)
                }
                Text(recording ? "Press a key" : display)
                    .font(.app(12, .medium))
                    .foregroundStyle(recording ? Ink.secondary : Ink.primary)
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .background(RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(Lit.raise.style(Surface.control)))
            .contentShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
        }
        .buttonStyle(.plain)
        .pointerCursor()
        .onChange(of: recording) { _, active in
            if active { install() } else { remove() }
        }
        .onDisappear { remove() }
        .accessibilityLabel("Dictation hotkey")
        .accessibilityValue(display)
    }

    private var display: String {
        hotkey == "fn" ? "Fn" : hotkey.uppercased()
    }

    private func install() {
        remove()
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if event.keyCode == 53 {
                recording = false
                return nil
            }
            var parts: [String] = []
            let flags = event.modifierFlags
            if flags.contains(.control) { parts.append("⌃") }
            if flags.contains(.option) { parts.append("⌥") }
            if flags.contains(.shift) { parts.append("⇧") }
            if flags.contains(.command) { parts.append("⌘") }
            let key: String
            switch event.keyCode {
            case 49: key = "Space"
            case 36: key = "Return"
            case 48: key = "Tab"
            case 51: key = "Delete"
            case 123: key = "←"
            case 124: key = "→"
            case 125: key = "↓"
            case 126: key = "↑"
            default:
                key = (event.charactersIgnoringModifiers ?? "").uppercased()
            }
            guard !key.isEmpty else { return nil }
            hotkey = parts.joined() + key
            recording = false
            sounds.play(.success, announce: false)
            return nil
        }
    }

    private func remove() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}
