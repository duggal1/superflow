import SwiftUI

enum Lit {
    case raise, inset, accent, press

    func style(_ fill: Color) -> AnyShapeStyle {
        switch self {
        case .raise:
            AnyShapeStyle(fill.shadow(.inner(color: .white.opacity(0.016), radius: 8, x: 0, y: 2))
                .shadow(.inner(color: .black.opacity(0.55), radius: 16, x: 0, y: -8)))
        case .inset:
            AnyShapeStyle(fill.shadow(.inner(color: .black.opacity(0.90), radius: 12, x: 0, y: 4))
                .shadow(.inner(color: .white.opacity(0.024), radius: 8, x: 0, y: -2)))
        case .accent:
            AnyShapeStyle(fill.shadow(.inner(color: .white.opacity(0.22), radius: 6, x: 0, y: 2))
                .shadow(.inner(color: .black.opacity(0.35), radius: 10, x: 0, y: -4)))
        case .press:
            AnyShapeStyle(fill.shadow(.inner(color: .black.opacity(0.90), radius: 12, x: 0, y: 4)))
        }
    }
}
