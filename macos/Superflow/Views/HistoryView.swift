import AppKit
import SwiftUI

struct HistoryView: View {
    @Environment(Store.self) private var store
    @Environment(NavigationModel.self) private var navigation
    @Environment(SoundPlayer.self) private var sounds

    @FocusState private var searchFocused: Bool
    @FocusState private var listFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            searchRow
            chips
            list
        }
        .padding(.horizontal, 24)
        .padding(.top, 34)
        .background(Surface.canvas)
        .onAppear { handleFocusToken() }
        .onChange(of: navigation.searchFocusToken) { _, _ in handleFocusToken() }
    }

    private var header: some View {
        HStack(alignment: .bottom) {
            PageHeader(title: "History",
                       subtitle: "\(store.dictations.count) dictations · \(store.totalWords.formatted()) words")
            Spacer()
            Text("⌘F to search")
                .font(Type.caption)
                .foregroundStyle(Ink.tertiary)
        }
        .padding(.bottom, 18)
    }

    private var searchRow: some View {
        HStack(spacing: 10) {
            RecessedField(radius: 16, padding: 12) {
                HStack(spacing: 8) {
                    PixelIcon(.search, size: 20, tint: Ink.tertiary)
                    TextField("Search transcriptions",
                              text: Binding(get: { store.search },
                                            set: { store.search = $0 }))
                        .textFieldStyle(.plain)
                        .font(Type.dense)
                        .foregroundStyle(Ink.primary)
                        .focused($searchFocused)
                        .focusEffectDisabled()
                        .onSubmit { listFocused = true }
                    if !store.search.isEmpty {
                        Button {
                            store.search = ""
                            sounds.play(.press, announce: false)
                        } label: {
                            PixelIcon(.minus, size: 20, tint: Ink.secondary)
                                .frame(width: 20, height: 20)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Clear search")
                        .pointerCursor()
                    }
                }
            }
            .frame(height: 38)
            .overlay {
                FocusRing(radius: 16, active: searchFocused)
            }
            .onTapGesture { searchFocused = true }

            if let app = store.appFilter {
                Button("Clear filter") {
                    store.appFilter = nil
                    sounds.play(.press, announce: false)
                }
                .buttonStyle(SmallPillButton(tint: Ink.secondary))
                .accessibilityLabel("Clear \(app) filter")
                .pointerCursor()
            }
        }
        .padding(.bottom, 10)
    }

    private var chips: some View {
        HStack(spacing: 6) {
            chip(title: "All", selected: store.appFilter == nil) {
                store.appFilter = nil
            }
            ForEach(store.appChips) { app in
                chip(title: app.name, selected: store.appFilter == app.bundleID) {
                    store.appFilter = store.appFilter == app.bundleID ? nil : app.bundleID
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.bottom, 14)
    }

    private func chip(title: String, selected: Bool, action: @escaping () -> Void) -> some View {
        ChipButton(title: title, selected: selected) {
            sounds.play(.press, announce: false)
            action()
        }
    }

    private var list: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 16) {
                    if store.grouped.isEmpty {
                        emptyState
                    } else {
                        ForEach(store.grouped) { group in
                            VStack(alignment: .leading, spacing: 8) {
                                dayHeader(group.day, items: group.items)
                                VStack(spacing: 2) {
                                    ForEach(group.items) { item in
                                        HistoryRow(
                                            item: item,
                                            expanded: store.expandedID == item.id,
                                            selected: store.selectedID == item.id && listFocused,
                                            onToggle: {
                                                listFocused = true
                                                sounds.play(.press, announce: false)
                                                store.toggleExpanded(item.id)
                                            },
                                            onCopy: {
                                                store.copy(item)
                                                sounds.play(.success)
                                            },
                                            onDelete: {
                                                store.delete(item)
                                                sounds.play(.error)
                                            }
                                        )
                                        .id(item.id)
                                    }
                                }
                            }
                        }
                    }
                }
                .padding(.bottom, 32)
            }
            .scrollIndicators(.hidden)
            .onChange(of: store.selectedID) { _, id in
                guard let id else { return }
                withAnimation(MotionTok.hover) { proxy.scrollTo(id, anchor: .center) }
            }
        }
        .focusable()
        .focusEffectDisabled()
        .focused($listFocused)
        .onKeyPress(.upArrow) {
            listFocused = true
            store.moveSelection(by: -1)
            return .handled
        }
        .onKeyPress(.downArrow) {
            listFocused = true
            store.moveSelection(by: 1)
            return .handled
        }
        .onKeyPress(.return) {
            if let id = store.selectedID { store.toggleExpanded(id) }
            return .handled
        }
        .onKeyPress(.escape) {
            if !store.search.isEmpty {
                store.search = ""
            } else if store.expandedID != nil {
                store.expandedID = nil
            } else {
                listFocused = false
            }
            return .handled
        }
        .onKeyPress(.delete) {
            if let item = store.dictation(store.selectedID) {
                store.delete(item)
                sounds.play(.error)
            }
            return .handled
        }
        .onKeyPress(characters: CharacterSet(charactersIn: "c")) { press in
            guard press.modifiers.contains(.command),
                  let item = store.dictation(store.selectedID) else { return .ignored }
            store.copy(item)
            sounds.play(.success)
            return .handled
        }
    }

    private func dayHeader(_ day: Date, items: [Dictation]) -> some View {
        HStack {
            Text(dayLabel(day))
                .font(Type.captionMedium)
                .foregroundStyle(Ink.secondary)
            Spacer()
            Text("\(items.reduce(0) { $0 + $1.wordCount }) words")
                .font(Type.caption)
                .monospacedDigit()
                .foregroundStyle(Ink.tertiary)
        }
        .padding(.horizontal, 4)
    }

    private func dayLabel(_ day: Date) -> String {
        let calendar = Calendar.current
        if calendar.isDateInToday(day) { return "Today" }
        if calendar.isDateInYesterday(day) { return "Yesterday" }
        return day.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day())
    }

    private var emptyState: some View {
        VStack(spacing: 8) {
            PixelIcon(.search, size: 20, tint: Ink.tertiary)
            Text("No dictations match")
                .font(Type.body)
                .foregroundStyle(Ink.secondary)
            Button("Clear filters") {
                store.search = ""
                store.appFilter = nil
            }
            .buttonStyle(SmallPillButton(tint: Ink.primary))
            .pointerCursor()
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 60)
    }

    private func handleFocusToken() {
        guard navigation.searchFocusToken > 0 else { return }
        DispatchQueue.main.async {
            searchFocused = true
        }
    }
}

private struct ChipButton: View {
    let title: String
    let selected: Bool
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 5) {
                if selected {
                    Rectangle()
                        .fill(Accent.blue650)
                        .frame(width: 3, height: 3)
                }
                Text(title)
                    .font(.app(12, selected ? .medium : .regular))
                    .foregroundStyle(selected ? Ink.primary : Ink.secondary)
            }
            .padding(.horizontal, 10)
            .frame(height: 26)
            .background(Capsule().fill(Lit.raise.style(hover ? Surface.controlHover : Surface.control)))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .pointerCursor()
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

private struct HistoryRow: View {
    let item: Dictation
    let expanded: Bool
    let selected: Bool
    let onToggle: () -> Void
    let onCopy: () -> Void
    let onDelete: () -> Void

    @State private var hover = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 10) {
                Rectangle()
                    .fill(selected ? Accent.blue650 : Color.clear)
                    .frame(width: 3, height: 3)
                Text(item.startedAt.formatted(date: .omitted, time: .shortened))
                    .font(.app(11))
                    .monospacedDigit()
                    .foregroundStyle(Ink.tertiary)
                    .frame(width: 58, alignment: .leading)
                AppTag(name: item.appName)
                Text(item.text)
                    .font(Type.dense)
                    .foregroundStyle(Ink.primary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(item.durationLabel)
                    .font(.app(11))
                    .monospacedDigit()
                    .foregroundStyle(Ink.tertiary)
                    .frame(width: 34, alignment: .trailing)
                if hover || expanded {
                    HStack(spacing: 2) {
                        IconButton(icon: .copy, label: "Copy dictation", size: 24, tone: Ink.secondary, action: onCopy)
                        IconButton(icon: .trash, label: "Delete dictation", size: 24, tone: Ink.secondary, action: onDelete)
                    }
                    .transition(.opacity)
                }
            }
            .padding(.leading, 10)
            .padding(.trailing, 8)
            .frame(height: 48)

            if expanded {
                VStack(alignment: .leading, spacing: 10) {
                    Text(item.text)
                        .font(Type.dense)
                        .foregroundStyle(Ink.primary)
                        .lineSpacing(3)
                        .fixedSize(horizontal: false, vertical: true)
                    AudioPreviewView(item: item, height: 34)
                    HStack(spacing: 8) {
                        Button("Copy") {
                            onCopy()
                        }
                        .buttonStyle(SmallPillButton(tint: Ink.primary))
                        .pointerCursor()
                        Button("Delete") {
                            onDelete()
                        }
                        .buttonStyle(SmallPillButton(tint: Ink.danger))
                        .pointerCursor()
                        Spacer()
                        if let window = item.windowTitle {
                            Text(window)
                                .font(Type.caption)
                                .foregroundStyle(Ink.tertiary)
                                .lineLimit(1)
                        }
                    }
                }
                .padding(.horizontal, 12)
                .padding(.top, 2)
                .padding(.bottom, 14)
            }
        }
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(Lit.raise.style(expanded || hover ? Surface.control : Surface.card))
        )
        .overlay {
            FocusRing(radius: 12, active: selected)
        }
        .contentShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .onTapGesture(perform: onToggle)
        .onHover { hovering in
            withAnimation(MotionTok.hover) { hover = hovering }
        }
        .pointerCursor()
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(item.appName), \(item.durationLabel), \(item.wordCount) words")
        .accessibilityValue(item.text)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { onToggle() }
    }
}
