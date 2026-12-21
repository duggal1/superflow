import SwiftUI

struct DashboardView: View {
    @Environment(Store.self) private var store
    @Environment(NavigationModel.self) private var navigation
    @Environment(SoundPlayer.self) private var sounds

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                header
                usageCard
                latestCard
                topAppsCard
            }
            .padding(.horizontal, 28)
            .padding(.top, 34)
            .padding(.bottom, 28)
            .frame(maxWidth: 680)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .scrollIndicators(.hidden)
        .background(Surface.canvas)
    }

    private var header: some View {
        HStack(alignment: .bottom) {
            PageHeader(title: "Dashboard",
                       subtitle: Date.now.formatted(.dateTime.weekday(.wide).month(.wide).day()))
            Spacer()
            if let latest = store.latest {
                Button("Open history") {
                    sounds.play(.press, announce: false)
                    navigation.select(.history)
                }
                .buttonStyle(SmallPillButton(tint: Ink.secondary))
                .pointerCursor()
                .accessibilityHint("Shows all dictations")
                .id(latest.id)
            }
        }
        .padding(.bottom, 2)
    }

    private var usageCard: some View {
        Card(padding: 20) {
            HStack(alignment: .top, spacing: 24) {
                VStack(alignment: .leading, spacing: 10) {
                    GroupLabel(text: "Today")
                    MetricText(value: format(store.todayWords), unit: "words")
                    Text("\(store.todayItems.count) dictations · \(store.timeSavedLabel) saved")
                        .font(Type.caption)
                        .foregroundStyle(Ink.secondary)
                    Spacer(minLength: 0)
                    HStack(spacing: 6) {
                        StatusDot(color: Accent.blue650, size: 4)
                        Text("\(format(store.totalWords)) words all time")
                            .font(Type.caption)
                            .foregroundStyle(Ink.tertiary)
                    }
                }
                .frame(width: 190, alignment: .leading)
                .frame(minHeight: 116, alignment: .topLeading)

                VStack(alignment: .leading, spacing: 10) {
                    HStack {
                        GroupLabel(text: "Last 7 days")
                        Spacer()
                        Text("\(store.week.reduce(0) { $0 + $1.words }) total")
                            .font(Type.caption)
                            .monospacedDigit()
                            .foregroundStyle(Ink.tertiary)
                    }
                    WeekChart(days: store.week, peak: store.weekPeak)
                }
            }
        }
    }

    private var latestCard: some View {
        Card(padding: 20) {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 8) {
                    GroupLabel(text: "Latest dictation")
                    Spacer()
                    if let latest = store.latest {
                        AppTag(name: latest.appName)
                        Text(latest.relative)
                            .font(Type.caption)
                            .foregroundStyle(Ink.tertiary)
                    }
                }

                if let latest = store.latest {
                    Text(latest.text)
                        .font(Type.body)
                        .foregroundStyle(Ink.primary)
                        .lineSpacing(3)
                        .lineLimit(3)
                        .fixedSize(horizontal: false, vertical: true)

                    AudioPreviewView(item: latest, height: 32)

                    HStack(spacing: 8) {
                        Button("Copy") {
                            store.copy(latest)
                            sounds.play(.success)
                        }
                        .buttonStyle(SmallPillButton(tint: Ink.primary))
                        .pointerCursor()

                        Button("Show in history") {
                            sounds.play(.press, announce: false)
                            navigation.select(.history)
                        }
                        .buttonStyle(SmallPillButton(tint: Ink.secondary))
                        .pointerCursor()

                        Spacer()

                        Text("\(latest.wordCount) words · \(latest.durationLabel)")
                            .font(Type.caption)
                            .monospacedDigit()
                            .foregroundStyle(Ink.tertiary)
                    }
                } else {
                    Text("No dictations yet.")
                        .font(Type.body)
                        .foregroundStyle(Ink.secondary)
                }
            }
        }
    }

    private var topAppsCard: some View {
        Card(padding: 20) {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    GroupLabel(text: "Top apps")
                    Spacer()
                    Text("by words")
                        .font(Type.caption)
                        .foregroundStyle(Ink.tertiary)
                }
                VStack(spacing: 2) {
                    ForEach(store.topApps) { app in
                        TopAppRow(app: app, peak: store.topApps.first?.words ?? 1)
                    }
                }
            }
        }
    }

    private func format(_ value: Int) -> String {
        value.formatted(.number.grouping(.automatic))
    }
}

private struct TopAppRow: View {
    let app: AppUsage
    let peak: Int

    var body: some View {
        HStack(spacing: 10) {
            Rectangle()
                .fill(Accent.blue650)
                .frame(width: 5, height: 5)
            Text(app.name)
                .font(Type.dense)
                .foregroundStyle(Ink.primary)
                .frame(width: 110, alignment: .leading)
            GeometryReader { proxy in
                HStack(spacing: 0) {
                    Rectangle()
                        .fill(Accent.blue650)
                        .frame(width: max(4, proxy.size.width * CGFloat(app.words) / CGFloat(max(peak, 1))))
                    Spacer(minLength: 0)
                }
            }
            .frame(height: 4)
            Text("\(app.words)")
                .font(.app(11)).monospacedDigit()
                .foregroundStyle(Ink.tertiary)
                .frame(width: 52, alignment: .trailing)
        }
        .frame(height: 34)
        .padding(.horizontal, 10)
        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Lit.raise.style(Surface.control)))
    }
}

struct AppTag: View {
    let name: String

    var body: some View {
        HStack(spacing: 5) {
            Rectangle()
                .fill(Ink.tertiary)
                .frame(width: 4, height: 4)
            Text(name)
                .font(Type.caption)
                .foregroundStyle(Ink.secondary)
        }
        .padding(.horizontal, 8)
        .frame(height: 20)
        .background(Capsule().fill(Lit.raise.style(Surface.control)))
    }
}
