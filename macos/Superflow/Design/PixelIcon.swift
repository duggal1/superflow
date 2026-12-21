import SwiftUI

enum PixelGlyph: String, CaseIterable {
    case mic, play, pause, copy, trash, search, check, chevron, plus, minus, gear, clock, home, download

    var rows: [String] {
        switch self {
        case .mic:
            return ["...##.....", "..####....", "..####....", "..####....", "..####....", "...##.....", ".#.##.#...", "..####....", "...##.....", ".........."]
        case .play:
            return ["..#.......", "..##......", "..###.....", "..####....", "..#####...", "..####....", "..###.....", "..##......", "..#.......", ".........."]
        case .pause:
            return ["..##..##..", "..##..##..", "..##..##..", "..##..##..", "..##..##..", "..##..##..", "..##..##..", "..##..##..", "..##..##..", ".........."]
        case .copy:
            return ["..######..", "..#....#..", "..#....#..", "######.#..", "#....#.#..", "#....#.#..", "#....###..", "#....#....", "#....#....", "######...."]
        case .trash:
            return ["...####...", "..#....#..", "##########", ".#.####.#.", ".#.####.#.", ".#.####.#.", ".#.####.#.", ".#.####.#.", "..######..", ".........."]
        case .search:
            return ["..####....", ".#....#...", "#......#..", "#......#..", "#......#..", ".#....#...", "..####.#..", ".......##.", "........##", ".........."]
        case .check:
            return ["..........", "........##", ".......##.", "......##..", "##...##...", ".##.##....", "..###.....", "...#......", "..........", ".........."]
        case .chevron:
            return ["..........", "..#.......", "..##......", "...##.....", "....##....", "...##.....", "..##......", "..#.......", "..........", ".........."]
        case .plus:
            return ["..........", "....##....", "....##....", "....##....", ".########.", ".########.", "....##....", "....##....", "....##....", ".........."]
        case .minus:
            return ["..........", "..........", "..........", "..........", ".########.", ".########.", "..........", "..........", "..........", ".........."]
        case .gear:
            return ["...####...", ".#.####.#.", "..##..##..", "###....###", "###....###", "###....###", "..##..##..", ".#.####.#.", "...####...", ".........."]
        case .clock:
            return ["..######..", ".#......#.", "#...##...#", "#...##...#", "#...####.#", "#........#", ".#......#.", "..######..", "..........", ".........."]
        case .home:
            return ["....##....", "...####...", "..######..", ".########.", "##########", "..######..", "..#....#..", "..#....#..", "..#....#..", ".........."]
        case .download:
            return ["....##....", "....##....", "....##....", ".########.", "..######..", "...####...", "....##....", "..........", "##########", ".........."]
        }
    }
}

struct PixelIcon: View {
    let glyph: PixelGlyph
    var size: CGFloat = 20
    var tint: Color = Ink.secondary

    init(_ glyph: PixelGlyph, size: CGFloat = 20, tint: Color = Ink.secondary) {
        self.glyph = glyph
        self.size = size
        self.tint = tint
    }

    var body: some View {
        Canvas(opaque: false, rendersAsynchronously: false) { context, canvas in
            // Ten-by-ten grid, two-point filled cells. The call sites all use a
            // 20pt frame so each cell lands on an exact pixel boundary.
            let cell: CGFloat = 2
            let inset = CGPoint(x: (canvas.width - cell * 10) / 2,
                                y: (canvas.height - cell * 10) / 2)
            for (row, line) in glyph.rows.enumerated() {
                for (column, ch) in line.enumerated() where ch == "#" {
                    let rect = CGRect(x: inset.x + CGFloat(column) * cell,
                                      y: inset.y + CGFloat(row) * cell,
                                      width: cell, height: cell)
                    context.fill(Path(rect), with: .color(tint), style: FillStyle(antialiased: false))
                }
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}
