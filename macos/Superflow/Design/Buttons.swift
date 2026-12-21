import SwiftUI

struct PillButton: ButtonStyle {
    enum Kind { case primary, secondary }
    var kind: Kind = .secondary

    func makeBody(configuration: Configuration) -> Body {
        Body(configuration: configuration, kind: kind)
    }

    struct Body: View {
        let configuration: Configuration
        let kind: Kind
        @State private var hover = false
        @Environment(\.isEnabled) private var enabled

        var body: some View {
            let pressed = configuration.isPressed
            let fill: Color = kind == .primary
                ? ((pressed || hover) ? Accent.blue700 : Accent.blue650)
                : (hover ? Surface.controlHover : Surface.control)
            let lit: Lit = pressed ? .press : (kind == .primary ? .accent : .raise)
            configuration.label
                .font(.app(13, .medium))
                .foregroundStyle(Ink.primary)
                .padding(.vertical, 6)
                .padding(.horizontal, 14)
                .frame(minHeight: 28)
                .background(Capsule().fill(enabled ? lit.style(fill) : AnyShapeStyle(fill)))
                .contentShape(Capsule())
                .scaleEffect(pressed ? 0.98 : 1)
                .opacity(enabled ? 1 : 0.4)
                .onHover { hover = enabled && $0 }
                .animation(MotionTok.hover, value: hover)
                .animation(pressed ? MotionTok.pressIn : MotionTok.pressOut, value: pressed)
                .pointerCursor(enabled)
        }
    }
}

struct SmallPillButton: ButtonStyle {
    var tint: Color = Ink.primary
    var hoverFill: Color = Surface.controlHover

    func makeBody(configuration: Configuration) -> Body {
        Body(configuration: configuration, tint: tint, hoverFill: hoverFill)
    }

    struct Body: View {
        let configuration: Configuration
        let tint: Color
        let hoverFill: Color
        @State private var hover = false
        @Environment(\.isEnabled) private var enabled

        var body: some View {
            let pressed = configuration.isPressed
            configuration.label
                .font(.app(12, .medium))
                .foregroundStyle(tint)
                .padding(.horizontal, 10)
                .frame(height: 26)
                .background(Capsule().fill(enabled
                    ? (pressed ? Lit.press.style(Surface.control) : Lit.raise.style(hover ? hoverFill : Surface.control))
                    : AnyShapeStyle(Surface.control)))
                .contentShape(Capsule())
                .opacity(enabled ? 1 : 0.4)
                .scaleEffect(pressed ? 0.98 : 1)
                .onHover { hover = enabled && $0 }
                .animation(MotionTok.hover, value: hover)
                .pointerCursor(enabled)
        }
    }
}

struct IconButton: View {
    let icon: PixelGlyph
    var label: String
    var size: CGFloat = 28
    var tone: Color = Ink.secondary
    var action: () -> Void

    @State private var hover = false
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        Button(action: action) {
            PixelIcon(icon, size: 20, tint: hover ? Ink.primary : tone)
                .frame(width: size, height: size)
        }
        .buttonStyle(IconButtonStyle(hover: hover, enabled: enabled))
        .onHover { hover = enabled && $0 }
        .animation(MotionTok.hover, value: hover)
        .accessibilityLabel(label)
        .pointerCursor(enabled)
    }

    private struct IconButtonStyle: ButtonStyle {
        let hover: Bool
        let enabled: Bool
        func makeBody(configuration: Configuration) -> some View {
            configuration.label
                .background(Circle().fill(configuration.isPressed
                    ? Lit.press.style(Surface.control)
                    : Lit.raise.style(hover ? Surface.controlHover : Surface.control)))
                .contentShape(Circle())
                .scaleEffect(configuration.isPressed ? 0.98 : 1)
                .opacity(enabled ? 1 : 0.4)
        }
    }
}
