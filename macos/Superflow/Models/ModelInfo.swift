import SwiftUI

struct ModelInfo: Identifiable, Equatable {
    enum Kind {
        case parakeet, s1, silero
    }

    let id: String
    let name: String
    let detail: String
    let kind: Kind
    let version: String
    let size: String
}

enum ModelsCatalog {
    static let all: [ModelInfo] = [
        ModelInfo(id: "parakeet", name: "Parakeet", detail: "Speech recognition", kind: .parakeet, version: "0.6.0", size: "574 MB"),
        ModelInfo(id: "s1", name: "S1 Mini", detail: "Transcript cleanup", kind: .s1, version: "1.2.1", size: "312 MB"),
        ModelInfo(id: "silero", name: "Silero VAD", detail: "Voice activity", kind: .silero, version: "4.0.0", size: "75 MB")
    ]
}

struct ModelLogo: View {
    let kind: ModelInfo.Kind
    var size: CGFloat = 36

    var body: some View {
        switch kind {
        case .parakeet:
            PixelLogo(kind: .nvidia, size: size)
        case .s1:
            PixelLogo(kind: .s1, size: size)
        case .silero:
            ZStack {
                Circle().fill(Lit.raise.style(Surface.control))
                Canvas { context, canvas in
                    let bars: [(CGFloat, CGFloat)] = [(0.3, 0.34), (0.5, 0.72), (0.7, 0.5)]
                    let cell = max(1, (canvas.width / 24).rounded(.down))
                    for (x, height) in bars {
                        let columns = max(1, Int((canvas.width * 0.09 / cell).rounded()))
                        let target = Int((canvas.height * height) / cell)
                        let start = (24 - target) / 2
                        for row in 0..<target {
                            for column in 0..<columns {
                                let rect = CGRect(x: canvas.width * x + CGFloat(column) * cell,
                                                  y: CGFloat(start + row) * cell,
                                                  width: cell, height: cell)
                                context.fill(Path(rect), with: .color(Ink.primary), style: FillStyle(antialiased: false))
                            }
                        }
                    }
                }
                .padding(5)
            }
            .frame(width: size, height: size)
            .accessibilityLabel("Silero")
        }
    }
}
