import AppKit
import ApplicationServices
import CoreGraphics
import AVFoundation
import Foundation
import IOKit.hid
import Observation

@MainActor
@Observable
final class PermissionsModel {
    enum Kind: String, CaseIterable, Identifiable {
        case microphone
        case accessibility
        case inputMonitoring
        case systemAudio

        var id: String { rawValue }

        var title: String {
            switch self {
            case .microphone: "Microphone"
            case .accessibility: "Accessibility"
            case .inputMonitoring: "Input Monitoring"
            case .systemAudio: "Screen Recording"
            }
        }

        var detail: String {
            switch self {
            case .microphone: "Capture your voice for dictation."
            case .accessibility: "Insert transcribed text into the app you are using."
            case .inputMonitoring: "Listen for the push-to-talk hotkey."
            case .systemAudio: "Record meeting audio from your Mac."
            }
        }
    }

    enum Status: String {
        case granted
        case denied
        case notDetermined

        var label: String {
            switch self {
            case .granted: "Granted"
            case .denied: "Not granted"
            case .notDetermined: "Not requested"
            }
        }
    }

    var microphone: Status = .notDetermined
    var accessibility: Status = .notDetermined
    var inputMonitoring: Status = .notDetermined
    var systemAudio: Status = .notDetermined

    private var asked: Set<Kind> {
        get {
            let raw = UserDefaults.standard.stringArray(forKey: "superflow.permissions.asked") ?? []
            return Set(raw.compactMap(Kind.init(rawValue:)))
        }
        set {
            UserDefaults.standard.set(newValue.map(\.rawValue), forKey: "superflow.permissions.asked")
        }
    }

    init() {
        refresh()
    }

    func status(_ kind: Kind) -> Status {
        switch kind {
        case .microphone: microphone
        case .accessibility: accessibility
        case .inputMonitoring: inputMonitoring
        case .systemAudio: systemAudio
        }
    }

    func refresh() {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: microphone = .granted
        case .denied, .restricted: microphone = .denied
        case .notDetermined: microphone = .notDetermined
        @unknown default: microphone = .denied
        }

        if AXIsProcessTrusted() {
            accessibility = .granted
        } else {
            accessibility = resolve(probe: false, asked: asked.contains(.accessibility))
        }

        let hidGranted = IOHIDCheckAccess(kIOHIDRequestTypeListenEvent) == kIOHIDAccessTypeGranted
        let listenGranted = CGPreflightListenEventAccess()
        inputMonitoring = resolve(probe: hidGranted || listenGranted,
                                  asked: asked.contains(.inputMonitoring))

        systemAudio = resolve(probe: CGPreflightScreenCaptureAccess(),
                              asked: asked.contains(.systemAudio))
    }

    private func resolve(probe: Bool, asked: Bool) -> Status {
        if probe { return .granted }
        return asked ? .denied : .notDetermined
    }

    func request(_ kind: Kind) async {
        switch kind {
        case .microphone:
            _ = await AVCaptureDevice.requestAccess(for: .audio)
        case .accessibility:
            let options = ["AXTrustedCheckOptionPrompt": true] as CFDictionary
            _ = AXIsProcessTrustedWithOptions(options)
        case .inputMonitoring:
            _ = CGRequestListenEventAccess()
            _ = IOHIDRequestAccess(kIOHIDRequestTypeListenEvent)
        case .systemAudio:
            _ = CGRequestScreenCaptureAccess()
        }
        var set = asked
        set.insert(kind)
        asked = set
        refresh()
    }

    func openSettings(_ kind: Kind) {
        let anchor: String
        switch kind {
        case .microphone: anchor = "Privacy_Microphone"
        case .accessibility: anchor = "Privacy_Accessibility"
        case .inputMonitoring: anchor = "Privacy_ListenEvent"
        case .systemAudio: anchor = "Privacy_ScreenCapture"
        }
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?\(anchor)") {
            NSWorkspace.shared.open(url)
        }
    }

    var allGranted: Bool {
        Kind.allCases.allSatisfy { status($0) == .granted }
    }

    var onboardingPermissions: [Kind] { [.microphone, .accessibility, .inputMonitoring] }
}
