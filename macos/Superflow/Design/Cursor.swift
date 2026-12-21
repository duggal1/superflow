import AppKit
import SwiftUI

extension NSCursor {
    static let superflowPointer: NSCursor = {
        let cells = [
            "....##..........",
            "...#..#.........",
            "...#..#.........",
            "...#..#.........",
            "...#..###.......",
            "...#..#..##.....",
            "...#..#..#.#....",
            "...#..#..#..#...",
            ".#.#..#..#..#...",
            "..#..#..#..#....",
            "...#.....#......",
            "...#.....#......",
            "....#....#......",
            "....#....#......",
            ".....#..#.......",
            "......##........"
        ]
        let n = 16
        var white = [[Bool]](repeating: [Bool](repeating: false, count: n), count: n)
        for (y, row) in cells.enumerated() {
            for (x, ch) in row.enumerated() where ch == "#" { white[y][x] = true }
        }
        let scale = 3
        let side = n * scale
        var pixels = [UInt8](repeating: 0, count: side * side * 4)
        func set(_ x: Int, _ y: Int, _ r: UInt8, _ g: UInt8, _ b: UInt8, _ a: UInt8) {
            guard x >= 0, x < side, y >= 0, y < side else { return }
            let i = (y * side + x) * 4
            pixels[i] = r; pixels[i + 1] = g; pixels[i + 2] = b; pixels[i + 3] = a
        }
        for y in 0..<n {
            for x in 0..<n where white[y][x] {
                for dy in -1...1 {
                    for dx in -1...1 {
                        let hx = x + dx, hy = y + dy
                        if hx >= 0, hx < n, hy >= 0, hy < n, white[hy][hx] { continue }
                        for sy in 0..<scale {
                            for sx in 0..<scale {
                                set(hx * scale + sx, hy * scale + sy, 0, 0, 0, 255)
                            }
                        }
                    }
                }
            }
        }
        for y in 0..<n {
            for x in 0..<n where white[y][x] {
                for sy in 0..<scale {
                    for sx in 0..<scale {
                        set(x * scale + sx, y * scale + sy, 255, 255, 255, 255)
                    }
                }
            }
        }
        guard let provider = CGDataProvider(data: Data(pixels) as CFData),
              let image = CGImage(width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 32,
                                  bytesPerRow: side * 4, space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                                  provider: provider, decode: nil, shouldInterpolate: false,
                                  intent: .defaultIntent) else {
            return .pointingHand
        }
        let ns = NSImage(cgImage: image, size: NSSize(width: 24, height: 24))
        return NSCursor(image: ns, hotSpot: NSPoint(x: 6, y: 22.5))
    }()
}

struct CursorArea: NSViewRepresentable {
    let cursor: NSCursor
    func makeNSView(context: Context) -> NSView { V(cursor) }
    func updateNSView(_ nsView: NSView, context: Context) {}

    final class V: NSView {
        let c: NSCursor
        init(_ c: NSCursor) { self.c = c; super.init(frame: .zero) }
        required init?(coder: NSCoder) { fatalError() }
        override func resetCursorRects() { addCursorRect(bounds, cursor: c) }
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }
}

extension View {
    func pointerCursor(_ on: Bool = true) -> some View {
        background {
            if on { CursorArea(cursor: .superflowPointer) }
        }
    }
}
