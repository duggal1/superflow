import AppKit
import Foundation
import Observation
import SwiftUI

@MainActor
@Observable
final class Store {
    var dictations: [Dictation]
    var selectedID: UUID?
    var expandedID: UUID?
    var search = ""
    var appFilter: String?
    var toast: ToastState?

    @ObservationIgnored private var expiry: Task<Void, Never>?

    struct ToastState: Equatable {
        var message: String
        var undoable: Bool
        var secondsLeft: Int
    }

    init() {
        var items = DemoData.make()
        var cache: [String: [Double]] = [:]
        for index in items.indices {
            guard let name = items[index].audioName else { continue }
            if let cached = cache[name] {
                items[index].peaks = cached
            } else {
                let url = Bundle.main.anyResource((name as NSString).deletingPathExtension,
                                              (name as NSString).pathExtension,
                                              subdirectories: ["Audio"])
                let peaks = url.map { AudioPeaks.compute(url: $0, bins: 128) } ?? AudioPeaks.synthetic()
                cache[name] = peaks
                items[index].peaks = peaks
            }
        }
        dictations = items
        selectedID = items.first?.id
    }

    var latest: Dictation? { dictations.first }

    var todayItems: [Dictation] {
        let calendar = Calendar.current
        return dictations.filter { calendar.isDateInToday($0.startedAt) }
    }

    var todayWords: Int { todayItems.reduce(0) { $0 + $1.wordCount } }
    var totalWords: Int { dictations.reduce(0) { $0 + $1.wordCount } }
    var totalSeconds: Int { Int(dictations.reduce(0) { $0 + $1.duration }) }
    var timeSavedLabel: String {
        let minutes = max(1, totalWords / 40)
        return minutes >= 60 ? "\(minutes / 60)h \(minutes % 60)m" : "\(minutes)m"
    }

    var week: [DayUsage] {
        let calendar = Calendar.current
        let today = calendar.startOfDay(for: Date())
        return (0..<7).reversed().map { offset in
            let day = calendar.date(byAdding: .day, value: -offset, to: today) ?? today
            let items = dictations.filter { calendar.isDate($0.startedAt, inSameDayAs: day) }
            return DayUsage(day: day,
                            words: items.reduce(0) { $0 + $1.wordCount },
                            dictations: items.count)
        }
    }

    var weekPeak: Int { max(1, week.map(\.words).max() ?? 1) }

    var topApps: [AppUsage] {
        var grouped: [String: (name: String, words: Int)] = [:]
        for item in dictations {
            let existing = grouped[item.appBundleID]
            grouped[item.appBundleID] = (existing?.name ?? item.appName,
                                         (existing?.words ?? 0) + item.wordCount)
        }
        return grouped
            .map { AppUsage(bundleID: $0.key, name: $0.value.name, words: $0.value.words) }
            .sorted { $0.words > $1.words }
            .prefix(3)
            .map { $0 }
    }

    var appChips: [AppUsage] {
        var grouped: [String: (name: String, count: Int)] = [:]
        for item in dictations {
            let existing = grouped[item.appBundleID]
            grouped[item.appBundleID] = (existing?.name ?? item.appName, (existing?.count ?? 0) + 1)
        }
        return grouped
            .map { AppUsage(bundleID: $0.key, name: $0.value.name, words: $0.value.count) }
            .sorted { $0.words > $1.words }
            .prefix(5)
            .map { $0 }
    }

    var filtered: [Dictation] {
        let needle = search.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return dictations.filter { item in
            let matchesApp = appFilter == nil || item.appBundleID == appFilter
            let matchesSearch = needle.isEmpty
                || item.text.lowercased().contains(needle)
                || item.appName.lowercased().contains(needle)
                || (item.windowTitle?.lowercased().contains(needle) ?? false)
            return matchesApp && matchesSearch
        }
    }

    var grouped: [DayGroup] {
        let calendar = Calendar.current
        var order: [Date] = []
        var buckets: [Date: [Dictation]] = [:]
        for item in filtered {
            let day = calendar.startOfDay(for: item.startedAt)
            if buckets[day] == nil { order.append(day) }
            buckets[day, default: []].append(item)
        }
        return order.map { DayGroup(day: $0, items: buckets[$0] ?? []) }
    }

    var firstResultID: UUID? { filtered.first?.id }

    func dictation(_ id: UUID?) -> Dictation? {
        guard let id else { return nil }
        return dictations.first { $0.id == id }
    }

    func moveSelection(by delta: Int) {
        let items = filtered
        guard !items.isEmpty else { return }
        guard let current = selectedID,
              let index = items.firstIndex(where: { $0.id == current }) else {
            selectedID = delta > 0 ? items.first?.id : items.last?.id
            return
        }
        let next = min(items.count - 1, max(0, index + delta))
        selectedID = items[next].id
    }

    func toggleExpanded(_ id: UUID) {
        expandedID = expandedID == id ? nil : id
        selectedID = id
    }

    func copy(_ item: Dictation) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(item.text, forType: .string)
        showToast("Copied to clipboard", undoable: false, seconds: 3)
    }

    func delete(_ item: Dictation) {
        guard let index = dictations.firstIndex(where: { $0.id == item.id }) else { return }
        _ = withAnimation {
            dictations.remove(at: index)
        }
        if expandedID == item.id { expandedID = nil }
        if selectedID == item.id { selectedID = dictations.first?.id }
        lastDeleted = item
        expiry?.cancel()
        toast = ToastState(message: "Dictation deleted", undoable: true, secondsLeft: 10)
        expiry = Task { [weak self] in
            for remaining in stride(from: 9, through: 1, by: -1) {
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled else { return }
                self?.toast?.secondsLeft = remaining
            }
            try? await Task.sleep(for: .seconds(1))
            guard !Task.isCancelled else { return }
            withAnimation(MotionTok.exit) { self?.toast = nil }
        }
    }

    func undoDelete() {
        guard let toast, toast.undoable else { return }
        expiry?.cancel()
        // The last deleted dictation is re-inserted in chronological order so the
        // list stays stable even when several deletions happen in a row.
        if let deleted = lastDeleted {
            withAnimation(MotionTok.enter) {
                dictations.append(deleted)
                dictations.sort { $0.startedAt > $1.startedAt }
            }
            selectedID = deleted.id
            lastDeleted = nil
        }
        withAnimation(MotionTok.exit) { self.toast = nil }
    }

    func showToast(_ message: String, undoable: Bool, seconds: Int) {
        expiry?.cancel()
        toast = ToastState(message: message, undoable: undoable, secondsLeft: seconds)
        expiry = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            guard !Task.isCancelled else { return }
            withAnimation(MotionTok.exit) { self?.toast = nil }
        }
    }

    @ObservationIgnored private var lastDeleted: Dictation?
}

struct DayGroup: Identifiable {
    let day: Date
    let items: [Dictation]
    var id: Date { day }
}
