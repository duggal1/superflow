import AVFoundation
import Foundation

enum AudioPeaks {
    static func compute(url: URL, bins: Int = 128) -> [Double] {
        guard let file = try? AVAudioFile(forReading: url) else { return synthetic(bins: bins) }
        let frames = AVAudioFrameCount(file.length)
        guard frames > 0,
              let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: frames) else {
            return synthetic(bins: bins)
        }
        do { try file.read(into: buffer) } catch { return synthetic(bins: bins) }
        guard let channels = buffer.floatChannelData else { return synthetic(bins: bins) }
        let count = Int(buffer.frameLength)
        guard count > 0 else { return synthetic(bins: bins) }
        let channel = channels[0]
        let step = max(1, count / bins)
        var values: [Double] = []
        values.reserveCapacity(bins)
        for index in 0..<bins {
            let lower = index * step
            let upper = min(count, lower + step)
            guard lower < upper else { values.append(0); continue }
            var sum = 0.0
            for i in lower..<upper {
                let sample = Double(channel[i])
                sum += sample * sample
            }
            values.append(sqrt(sum / Double(upper - lower)))
        }
        let peak = max(values.max() ?? 0, 0.0001)
        let normalized = values.map { min(1, pow($0 / peak, 0.7)) }
        return normalized.enumerated().map { index, value in
            // A gentle floor keeps silence readable as a row of cells.
            max(value, index.isMultiple(of: 17) ? 0.08 : 0.03)
        }
    }

    static func synthetic(bins: Int = 128) -> [Double] {
        (0..<bins).map { index in
            let a = sin(Double(index) * 0.41) * 0.24
            let b = sin(Double(index) * 0.13 + 1.7) * 0.30
            let envelope = 0.42 + 0.38 * sin(Double(index) / Double(bins) * .pi)
            return max(0.03, min(1, envelope + a + b))
        }
    }
}
