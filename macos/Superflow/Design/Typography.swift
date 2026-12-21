import AppKit
import CoreText
import SwiftUI

enum AppFont {
    static let postScript = "InstrumentSans-Regular"
    static let family = "Instrument Sans"

    @discardableResult
    static func register() -> Bool {
        guard let url = Bundle.main.anyResource("InstrumentSans-Variable", "ttf", subdirectories: ["Fonts"]) else {
            return false
        }
        var error: Unmanaged<CFError>?
        return CTFontManagerRegisterFontsForURL(url as CFURL, .process, &error)
    }

    static func font(_ size: CGFloat, _ weight: Font.Weight) -> Font {
        let value: CGFloat
        switch weight {
        case .semibold: value = 600
        case .medium: value = 500
        case .bold: value = 700
        default: value = 400
        }
        let tag = "wght".utf8.reduce(0) { ($0 << 8) | Int($1) }
        let descriptor = NSFontDescriptor(fontAttributes: [
            .name: postScript,
            NSFontDescriptor.AttributeName.variation: [tag: value]
        ])
        if let ns = NSFont(descriptor: descriptor, size: size) {
            return Font(ns)
        }
        if let ns = NSFont(name: postScript, size: size) {
            return Font(ns)
        }
        if let ns = NSFont(name: family, size: size) {
            return Font(ns)
        }
        return .system(size: size, weight: weight)
    }
}

extension Font {
    static func app(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
        AppFont.font(size, weight)
    }
}

enum Type {
    static let hero = Font.app(24, .medium)
    static let title = Font.app(16, .medium)
    static let body = Font.app(14)
    static let dense = Font.app(13)
    static let denseMedium = Font.app(13, .medium)
    static let caption = Font.app(12)
    static let captionMedium = Font.app(12, .medium)
}
