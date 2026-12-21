import SwiftUI

struct FocusRing: View {
    var radius: CGFloat = Radius.focus
    var active = false

    var body: some View {
        RoundedRectangle(cornerRadius: radius, style: .continuous)
            .strokeBorder(Color.white.opacity(0.24), lineWidth: 3)
            .opacity(active ? 1 : 0)
            .allowsHitTesting(false)
    }
}

private struct KeyboardFocus: ViewModifier {
    @FocusState private var focused: Bool
    let radius: CGFloat
    func body(content: Content) -> some View {
        content
            .focusable()
            .focusEffectDisabled()
            .focused($focused)
            .overlay { FocusRing(radius: radius, active: focused) }
    }
}

extension View {
    func keyboardFocusRing(radius: CGFloat = Radius.focus) -> some View {
        modifier(KeyboardFocus(radius: radius))
    }
}
