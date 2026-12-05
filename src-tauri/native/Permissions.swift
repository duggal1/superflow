import AppKit
import AVFoundation
import ApplicationServices
import IOKit.hid
import Foundation

// Native queries adapted from Superflow 2's SystemPermissionGate.
@_cdecl("superflow_permission_status")
public func permissionStatus(_ kind: Int32) -> Int32 {
    switch kind {
    case 0:
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: return 1
        case .notDetermined: return 0
        default: return 2
        }
    case 1: return AXIsProcessTrusted() ? 1 : (UserDefaults.standard.bool(forKey: "permission.asked.1") ? 2 : 0)
    case 2: return CGPreflightListenEventAccess() && IOHIDCheckAccess(kIOHIDRequestTypeListenEvent) == kIOHIDAccessTypeGranted ? 1 : (UserDefaults.standard.bool(forKey: "permission.asked.2") ? 2 : 0)
    default: return 3
    }
}

@_cdecl("superflow_request_permission")
public func requestPermission(_ kind: Int32, _ settings: Int32) {
    DispatchQueue.main.async {
        if settings == 0 {
            UserDefaults.standard.set(true, forKey: "permission.asked.\(kind)")
            switch kind {
            case 0: AVCaptureDevice.requestAccess(for: .audio) { _ in }
            case 1: _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
            case 2:
                _ = CGRequestListenEventAccess()
                _ = IOHIDRequestAccess(kIOHIDRequestTypeListenEvent)
            default: return
            }
        } else {
            let pane: String
            switch kind {
            case 0: pane = "Privacy_Microphone"
            case 1: pane = "Privacy_Accessibility"
            case 2: pane = "Privacy_ListenEvent"
            default: return
            }
            if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?" + pane) {
                NSWorkspace.shared.open(url)
            }
        }
    }
}
