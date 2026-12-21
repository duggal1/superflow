import Foundation

struct Dictation: Identifiable, Codable, Equatable {
    var id: UUID
    var text: String
    var appBundleID: String
    var appName: String
    var windowTitle: String?
    var startedAt: Date
    var duration: TimeInterval
    var audioName: String?
    var peaks: [Double]

    var wordCount: Int { text.split(whereSeparator: \.isWhitespace).count }
    var firstLine: String {
        text.split(separator: "\n").first.map(String.init) ?? text
    }
    var relative: String {
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .short
        return formatter.localizedString(for: startedAt, relativeTo: Date())
    }
    var durationLabel: String {
        let s = Int(duration.rounded())
        return s >= 60 ? "\(s / 60)m \(s % 60)s" : "\(s)s"
    }
}

struct DayUsage: Identifiable {
    var id: Date { day }
    let day: Date
    let words: Int
    let dictations: Int
}

struct AppUsage: Identifiable {
    var id: String { bundleID }
    let bundleID: String
    let name: String
    let words: Int
}

enum DemoData {
    static func make() -> [Dictation] {
        let now = Date()
        let seeds: [(String, String, String, String?, Int, String)] = [
            ("Let's move the launch review to Thursday. Keep the onboarding copy short and make the download state obvious.", "com.apple.TextEdit", "TextEdit", "Launch notes", 0, "demo-a"),
            ("The dashboard should answer one question first. Everything else can wait until someone asks for it.", "com.google.Chrome", "Chrome", "Design review", -1, "demo-b"),
            ("Copy this note into the release thread, then remind me to check the signing certificate before we ship.", "com.apple.mail", "Mail", "Re: Release checklist", -1, "demo-c"),
            ("Draft a short reply to the customer and keep the tone direct. No apology paragraph.", "com.apple.mail", "Mail", "Support inbox", -2, "demo-a"),
            ("Rename the branch to feat/dashboard-usage and open the pull request when the build is green.", "com.apple.Terminal", "Terminal", "superflow", -2, "demo-b"),
            ("Three things for tomorrow: finish the permissions row, test the slider, and send the invite.", "com.apple.TextEdit", "TextEdit", "Tomorrow", -3, "demo-c"),
            ("The waveform should scrub under the pointer and the transcript should stay clamped to three lines.", "com.apple.TextEdit", "TextEdit", "Audio preview", -3, "demo-a"),
            ("Ask the team whether the history list should group by day or by app. Day first, app as a filter.", "com.apple.TextEdit", "TextEdit", "History UX", -4, "demo-b"),
            ("Keep the window at eight hundred and twenty by five hundred and sixty. The sidebar is one hundred and sixty.", "com.apple.TextEdit", "TextEdit", "Spec", -4, "demo-c"),
            ("Check that the shader pauses when the window is occluded and stays static under Reduce Motion.", "com.apple.Terminal", "Terminal", "shader", -5, "demo-a"),
            ("The primary action is blue. Secondary is twelve twelve twelve. No white primary buttons.", "com.apple.TextEdit", "TextEdit", "Design system", -5, "demo-b"),
            ("Send the final build to the team and note that the signing identity is stable now.", "com.apple.mail", "Mail", "Build", -6, "demo-c")
        ]
        return seeds.enumerated().map { index, seed in
            Dictation(id: UUID(),
                      text: seed.0,
                      appBundleID: seed.1,
                      appName: seed.2,
                      windowTitle: seed.3,
                      startedAt: Calendar.current.date(byAdding: .hour, value: seed.4 * 5 - index, to: now) ?? now,
                      duration: 8 + Double(abs(seed.4) * 3 + index % 4),
                      audioName: "\(seed.5).m4a",
                      peaks: [])
        }
    }
}
