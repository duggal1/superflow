import AppKit
import AVFoundation
import Foundation
import Observation

@MainActor
@Observable
final class SoundPlayer {
    enum Cue: String, CaseIterable {
        case press
        case toggleOn = "toggle-on"
        case toggleOff = "toggle-off"
        case success
        case error
        case recordStart = "record-start"
        case recordStop = "record-stop"
        case sliderTick = "slider-tick"

        var file: String { rawValue }

        var announcement: String {
            switch self {
            case .press: "Pressed"
            case .toggleOn: "On"
            case .toggleOff: "Off"
            case .success: "Done"
            case .error: "Failed"
            case .recordStart: "Recording"
            case .recordStop: "Stopped"
            case .sliderTick: ""
            }
        }

        var visualCells: Int {
            switch self {
            case .press: 1
            case .toggleOn, .toggleOff: 2
            case .success: 3
            case .error: 2
            case .recordStart, .recordStop: 3
            case .sliderTick: 1
            }
        }
    }

    var lastCue: Cue?
    var pulse: Int = 0
    private(set) var capturing = false

    @ObservationIgnored private let settings: AppSettings
    @ObservationIgnored private var players: [Cue: AVAudioPlayer] = [:]

    init(settings: AppSettings) {
        self.settings = settings
        for cue in Cue.allCases {
            guard let url = Bundle.main.anyResource(cue.file, "caf", subdirectories: ["Sounds"]) else { continue }
            if let player = try? AVAudioPlayer(contentsOf: url) {
                player.prepareToPlay()
                players[cue] = player
            }
        }
    }

    func play(_ cue: Cue, announce: Bool = true) {
        guard settings.soundsEnabled, !capturing else { return }
        if let player = players[cue] {
            player.stop()
            player.currentTime = 0
            player.volume = Float(max(0, min(1, settings.volume)))
            player.play()
        }
        lastCue = cue
        pulse += 1
        if announce, !cue.announcement.isEmpty {
            NSAccessibility.post(
                element: NSApp as Any,
                notification: .announcementRequested,
                userInfo: [
                    .announcement: cue.announcement,
                    .priority: NSAccessibilityPriorityLevel.medium.rawValue
                ]
            )
        }
    }

    /// Capturing the microphone must never play UI sound back into the input.
    func setCapturing(_ value: Bool) {
        if value {
            for player in players.values { player.stop() }
        }
        capturing = value
    }
}
