import Foundation
import Observation

@MainActor
@Observable
final class AppSettings {
    var soundsEnabled: Bool { didSet { save() } }
    var volume: Double { didSet { save() } }
    var inputGain: Double { didSet { save() } }
    var hotkey: String { didSet { save() } }
    var inputDevice: String { didSet { save() } }
    var retentionDays: Int { didSet { save() } }
    var maxLengthMinutes: Int { didSet { save() } }
    var onboardingComplete: Bool { didSet { save() } }

    @ObservationIgnored private let defaults = UserDefaults.standard

    init() {
        soundsEnabled = defaults.object(forKey: "soundsEnabled") as? Bool ?? true
        volume = defaults.object(forKey: "volume") as? Double ?? 0.5
        inputGain = defaults.object(forKey: "inputGain") as? Double ?? 0
        hotkey = defaults.string(forKey: "hotkey") ?? "fn"
        inputDevice = defaults.string(forKey: "inputDevice") ?? "MacBook Pro Microphone"
        retentionDays = defaults.object(forKey: "retentionDays") as? Int ?? 30
        maxLengthMinutes = defaults.object(forKey: "maxLengthMinutes") as? Int ?? 5
        onboardingComplete = defaults.object(forKey: "onboardingComplete") as? Bool ?? false
    }

    private func save() {
        defaults.set(soundsEnabled, forKey: "soundsEnabled")
        defaults.set(volume, forKey: "volume")
        defaults.set(inputGain, forKey: "inputGain")
        defaults.set(hotkey, forKey: "hotkey")
        defaults.set(inputDevice, forKey: "inputDevice")
        defaults.set(retentionDays, forKey: "retentionDays")
        defaults.set(maxLengthMinutes, forKey: "maxLengthMinutes")
        defaults.set(onboardingComplete, forKey: "onboardingComplete")
    }
}
