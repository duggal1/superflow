import AppKit
import SwiftUI

extension Dictation {
    var audioURL: URL? {
        guard let audioName else { return nil }
        let ext = (audioName as NSString).pathExtension
        let base = (audioName as NSString).deletingPathExtension
        return Bundle.main.anyResource(base, ext, subdirectories: ["Audio"])
    }
}

struct AudioPreviewView: View {
    let item: Dictation
    var height: CGFloat = 30

    @State private var player = ClipPlayer()
    @State private var hover = false
    @Environment(SoundPlayer.self) private var sounds

    var body: some View {
        HStack(spacing: 10) {
            Button {
                if !player.isPlaying { sounds.play(.press, announce: false) }
                player.toggle()
            } label: {
                PixelIcon(player.isPlaying ? .pause : .play, size: 20, tint: Ink.primary)
                    .frame(width: 28, height: 28)
            }
            .buttonStyle(PlayButtonStyle())
            .accessibilityLabel(player.isPlaying ? "Pause preview" : "Play preview")
            .pointerCursor()

            PixelWaveform(peaks: item.peaks,
                          progress: player.progress,
                          height: height)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { value in
                            guard dimension > 0 else { return }
                            player.seek(to: value.location.x / dimension)
                        }
                )
                .background {
                    GeometryReader { proxy in
                        Color.clear.preference(key: WaveWidthKey.self, value: proxy.size.width)
                    }
                }
                .onPreferenceChange(WaveWidthKey.self) { dimension = $0 }
                .accessibilityElement()
                .accessibilityLabel("Audio waveform")
                .accessibilityValue("\(Int(player.progress * 100)) percent")
                .accessibilityAdjustableAction { direction in
                    let step = 0.05
                    switch direction {
                    case .increment: player.seek(to: player.progress + step)
                    case .decrement: player.seek(to: player.progress - step)
                    @unknown default: break
                    }
                }

            Text(player.isPlaying ? player.remainingLabel : item.durationLabel)
                .font(.app(11)).monospacedDigit()
                .foregroundStyle(Ink.tertiary)
                .frame(width: 34, alignment: .trailing)
        }
        .onAppear { player.load(item.audioURL) }
        .onChange(of: item.id) { _, _ in player.load(item.audioURL) }
        .onDisappear { player.pause() }
    }

    @State private var dimension: CGFloat = 0
}

private struct WaveWidthKey: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) {
        value = max(value, nextValue())
    }
}

struct PixelWaveform: View {
    let peaks: [Double]
    let progress: Double
    var height: CGFloat = 30

    var body: some View {
        Canvas(opaque: false, rendersAsynchronously: false) { context, size in
            guard !peaks.isEmpty else { return }
            let cell: CGFloat = 2
            let gap: CGFloat = 1
            let columns = max(1, Int((size.width + gap) / (cell + gap)))
            let playedColumns = Int(Double(columns) * progress)
            for column in 0..<columns {
                let sourceIndex = min(peaks.count - 1, Int(Double(column) / Double(columns) * Double(peaks.count)))
                let value = max(0.05, min(1, peaks[sourceIndex]))
                let barHeight = max(cell, (size.height * CGFloat(value)).rounded())
                let x = CGFloat(column) * (cell + gap)
                let rect = CGRect(x: x, y: (size.height - barHeight) / 2, width: cell, height: barHeight)
                let color = column <= playedColumns ? Accent.blue650 : Ink.tertiary.opacity(0.42)
                context.fill(Path(rect), with: .color(color))
            }
        }
        .frame(height: height)
        .accessibilityHidden(true)
    }
}

struct PlayButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(Circle().fill(configuration.isPressed
                ? Lit.press.style(Surface.control)
                : Lit.raise.style(Surface.control)))
            .contentShape(Circle())
            .scaleEffect(configuration.isPressed ? 0.96 : 1)
    }
}
