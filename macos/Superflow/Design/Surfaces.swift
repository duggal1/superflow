import SwiftUI

struct Slab<Content: View>: View {
    var fill: Color = Surface.card
    var radius: CGFloat = Radius.panel
    var lit: Lit = .raise
    var padding: CGFloat = 0
    @ViewBuilder var content: () -> Content

    var body: some View {
        content()
            .padding(padding)
            .background(RoundedRectangle(cornerRadius: radius, style: .continuous).fill(lit.style(fill)))
    }
}

struct Pill<Content: View>: View {
    var fill: Color = Surface.control
    var lit: Lit = .raise
    var padding: CGFloat = 0
    @ViewBuilder var content: () -> Content

    var body: some View {
        content()
            .padding(padding)
            .background(Capsule().fill(lit.style(fill)))
    }
}

struct Card<Content: View>: View {
    var padding: CGFloat = 14
    @ViewBuilder var content: () -> Content

    var body: some View {
        content()
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: Radius.card, style: .continuous)
                .fill(Lit.raise.style(Surface.card)))
    }
}

struct RecessedField<Content: View>: View {
    var radius: CGFloat = Radius.panel
    var padding: CGFloat = 12
    @ViewBuilder var content: () -> Content

    var body: some View {
        content()
            .padding(.horizontal, padding)
            .padding(.vertical, 8)
            .background(RoundedRectangle(cornerRadius: radius, style: .continuous)
                .fill(Lit.inset.style(Surface.recessed)))
    }
}

struct RowGroup<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        VStack(spacing: 2) { content() }
            .clipShape(RoundedRectangle(cornerRadius: Radius.panel, style: .continuous))
    }
}
