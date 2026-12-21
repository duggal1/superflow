import AppKit
import SwiftUI

extension Color {
    init(hex: UInt32, alpha: Double = 1) {
        self.init(.sRGB,
                  red: Double((hex >> 16) & 0xFF) / 255,
                  green: Double((hex >> 8) & 0xFF) / 255,
                  blue: Double(hex & 0xFF) / 255,
                  opacity: alpha)
    }
}

enum Surface {
    static let canvas = Color(hex: 0x000000)
    static let card = Color(hex: 0x0A0A0A)
    static let control = Color(hex: 0x121212)
    static let controlHover = Color(hex: 0x141414)
    static let recessed = Color(hex: 0x050505)
    static let recessedHover = Color(hex: 0x000000)
    static let popover = Color(hex: 0x171717)
    static let chartDim = Color(hex: 0x2A2A2A)
    static let successTint = Color(hex: 0x08140C)
}

enum Accent {
    static let blue650 = Color(hex: 0x2159E2)
    static let blue700 = Color(hex: 0x1D4ED8)
}

enum Ink {
    static let primary = Color(hex: 0xF2F2F2)
    static let secondary = Color(hex: 0x8C8C8C)
    static let tertiary = Color(hex: 0x5C5C5C)
    static let danger = Color(hex: 0xE5484D)
    static let success = Color(hex: 0x7ED69A)
}

enum Space {
    static let xxs: CGFloat = 4
    static let xs: CGFloat = 8
    static let sm: CGFloat = 12
    static let md: CGFloat = 16
    static let lg: CGFloat = 24
    static let xl: CGFloat = 32
    static let xxl: CGFloat = 48
}

enum Radius {
    static let card: CGFloat = 40
    static let panel: CGFloat = 28
    static let popover: CGFloat = 20
    static let rowGap: CGFloat = 6
    static let field: CGFloat = 12
    static let focus: CGFloat = 10
}

enum MotionTok {
    static let hover = Animation.timingCurve(0.22, 1, 0.36, 1, duration: 0.12)
    static let pressIn = Animation.easeOut(duration: 0.09)
    static let pressOut = Animation.easeOut(duration: 0.16)
    static let enter = Animation.timingCurve(0.22, 1, 0.36, 1, duration: 0.32)
    static let exit = Animation.easeOut(duration: 0.20)
    static let morph = Animation.interpolatingSpring(stiffness: 380, damping: 40)
    static let settle = Animation.timingCurve(0.23, 1, 0.32, 1, duration: 0.28)
}
