import AVFoundation
import Foundation
import Observation

@MainActor
@Observable
final class ClipPlayer {
    private(set) var isPlaying = false
    private(set) var currentTime: TimeInterval = 0
    private(set) var duration: TimeInterval = 0
    private(set) var loaded = false

    var progress: Double {
        guard duration > 0 else { return 0 }
        return min(1, max(0, currentTime / duration))
    }

    var remainingLabel: String {
        let value = max(0, duration - currentTime)
        let seconds = Int(value.rounded(.down))
        return String(format: "%d:%02d", seconds / 60, seconds % 60)
    }

    @ObservationIgnored private var player: AVAudioPlayer?
    @ObservationIgnored private var ticker: Task<Void, Never>?
    @ObservationIgnored private var currentURL: URL?

    func load(_ url: URL?) {
        guard url != currentURL else { return }
        stop()
        currentURL = url
        guard let url else {
            player = nil
            duration = 0
            currentTime = 0
            loaded = false
            return
        }
        player = try? AVAudioPlayer(contentsOf: url)
        player?.prepareToPlay()
        duration = player?.duration ?? 0
        currentTime = 0
        loaded = duration > 0
    }

    func toggle() {
        isPlaying ? pause() : play()
    }

    func play() {
        guard let player, duration > 0 else { return }
        if currentTime >= duration - 0.05 {
            currentTime = 0
            player.currentTime = 0
        }
        player.play()
        isPlaying = true
        startTicker()
    }

    func pause() {
        player?.pause()
        isPlaying = false
        ticker?.cancel()
        ticker = nil
    }

    func stop() {
        player?.stop()
        player?.currentTime = 0
        isPlaying = false
        currentTime = 0
        ticker?.cancel()
        ticker = nil
    }

    func seek(to fraction: Double) {
        guard let player, duration > 0 else { return }
        let clamped = min(1, max(0, fraction))
        let time = clamped * duration
        player.currentTime = time
        currentTime = time
    }

    private func startTicker() {
        ticker?.cancel()
        ticker = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(33))
                guard let self else { return }
                guard let player = self.player else { return }
                self.currentTime = player.currentTime
                if !player.isPlaying {
                    self.isPlaying = false
                    if self.currentTime >= self.duration - 0.08 {
                        player.currentTime = 0
                        self.currentTime = 0
                    }
                    self.ticker = nil
                    return
                }
            }
        }
    }
}
