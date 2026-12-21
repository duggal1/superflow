import SwiftUI

struct PageHeader: View {
    let title: String
    let subtitle: String

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(Type.hero)
                .foregroundStyle(Ink.primary)
            Text(subtitle)
                .font(Type.body)
                .foregroundStyle(Ink.secondary)
        }
    }
}

struct GroupLabel: View {
    let text: String

    var body: some View {
        Text(text.uppercased())
            .font(Type.captionMedium)
            .tracking(0.9)
            .foregroundStyle(Ink.tertiary)
    }
}

struct StatusDot: View {
    var color: Color = Ink.success
    var size: CGFloat = 5

    var body: some View {
        Rectangle()
            .fill(color)
            .frame(width: size, height: size)
    }
}

struct MetricText: View {
    let value: String
    let unit: String

    var body: some View {
        HStack(alignment: .lastTextBaseline, spacing: 5) {
            Text(value)
                .font(.app(28, .medium))
                .monospacedDigit()
                .foregroundStyle(Ink.primary)
            Text(unit)
                .font(Type.caption)
                .foregroundStyle(Ink.secondary)
        }
    }
}

struct WeekChart: View {
    let days: [DayUsage]
    let peak: Int

    private var labels: [String] {
        let formatter = DateFormatter()
        formatter.dateFormat = "EEEEE"
        return days.map { formatter.string(from: $0.day) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Canvas { context, size in
                let count = max(1, days.count)
                let gap: CGFloat = 8
                let columnWidth = max(6, (size.width - gap * CGFloat(count - 1)) / CGFloat(count))
                let cell: CGFloat = 2
                let rowGap: CGFloat = 1
                let rows = max(1, Int((size.height + rowGap) / (cell + rowGap)))
                for (index, day) in days.enumerated() {
                    let ratio: Double = Double(day.words) / Double(max(peak, 1))
                    let scaled: Double = (ratio * Double(rows)).rounded()
                    let filled: Int = day.words == 0 ? 0 : max(1, Int(scaled))
                    let x = CGFloat(index) * (columnWidth + gap)
                    for row in 0..<rows {
                        let active = row < filled
                        let color = active ? Accent.blue650 : Surface.chartDim
                        let y = size.height - CGFloat(row + 1) * (cell + rowGap)
                        let rect = CGRect(x: x, y: y, width: columnWidth, height: cell)
                        context.fill(Path(rect), with: .color(color))
                    }
                }
            }
            .frame(height: 58)

            HStack(spacing: 8) {
                ForEach(Array(labels.enumerated()), id: \.offset) { _, label in
                    Text(label)
                        .font(Type.caption)
                        .foregroundStyle(Ink.tertiary)
                        .frame(maxWidth: .infinity)
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Words dictated over the last seven days")
        .accessibilityValue(days.map { "\($0.words)" }.joined(separator: ", "))
    }
}

struct SoundPulse: View {
    @Environment(SoundPlayer.self) private var sounds

    var body: some View {
        HStack(spacing: 3) {
            ForEach(0..<4, id: \.self) { index in
                Rectangle()
                    .fill(index < (sounds.lastCue?.visualCells ?? 0) ? Accent.blue650 : Surface.chartDim)
                    .frame(width: 3, height: 3 + CGFloat(index) * 2)
            }
        }
        .frame(height: 10, alignment: .bottom)
        .animation(MotionTok.hover, value: sounds.pulse)
        .accessibilityHidden(true)
    }
}

struct ToastView: View {
    let toast: Store.ToastState
    var undo: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            Group {
                if toast.undoable {
                    Rectangle()
                        .fill(Accent.blue650)
                        .frame(width: 4, height: 4)
                }
            }
            Text(toast.message)
                .font(Type.denseMedium)
                .foregroundStyle(Ink.primary)
            if toast.undoable {
                Button("Undo", action: undo)
                    .buttonStyle(SmallPillButton(tint: Ink.primary))
                    .keyboardShortcut("z", modifiers: .command)
            }
            CountdownPixels(secondsLeft: toast.secondsLeft, total: toast.undoable ? 10 : 3)
                .frame(width: 52, height: 4)
        }
        .padding(.leading, 14)
        .padding(.trailing, 8)
        .frame(height: 40)
        .background(Capsule().fill(Lit.raise.style(Surface.popover)))
        .padding(.bottom, 20)
        .transition(.move(edge: .bottom).combined(with: .opacity))
        .accessibilityElement(children: .combine)
    }
}

private struct CountdownPixels: View {
    let secondsLeft: Int
    let total: Int

    var body: some View {
        Canvas { context, size in
            let cells = 18
            let gap: CGFloat = 1
            let width = (size.width - gap * CGFloat(cells - 1)) / CGFloat(cells)
            let lit = Int((Double(max(0, secondsLeft)) / Double(max(1, total))) * Double(cells))
            for index in 0..<cells {
                let rect = CGRect(x: CGFloat(index) * (width + gap), y: 0, width: width, height: size.height)
                context.fill(Path(rect), with: .color(index < lit ? Accent.blue650 : Surface.chartDim))
            }
        }
        .accessibilityHidden(true)
    }
}
