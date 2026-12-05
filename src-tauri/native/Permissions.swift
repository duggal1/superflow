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

import CoreGraphics
import Carbon.HIToolbox

private var hotkeyMonitor: Any?
private var localMonitor: Any?
private var focusAtStart: AXUIElement?
private var focusPID: pid_t = 0
private var verification: (pid: pid_t, element: AXUIElement, expected: String)?
private var pendingRestore: (() -> Void)?
private var restoreGeneration: UInt64 = 0
private var notch: NSPanel?
private var notchView: PixelNotchView?
private var keyHeld = false
private var captureScreen: NSScreen?
private var notchGeneration: UInt64 = 0
private var previousNotchPhase: Int32 = 0

private func focused(_ pid: pid_t) -> AXUIElement? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(AXUIElementCreateApplication(pid), kAXFocusedUIElementAttribute as CFString, &value) == .success,
          let value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
    return (value as! AXUIElement)
}
private func textAttribute(_ e: AXUIElement, _ name: String) -> String? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(e, name as CFString, &value) == .success else { return nil }
    return value as? String
}
@_cdecl("superflow_target")
public func currentTarget() -> Int32 {
    guard let app = NSWorkspace.shared.frontmostApplication,
          app.processIdentifier != ProcessInfo.processInfo.processIdentifier else { return 0 }
    focusPID = app.processIdentifier
    focusAtStart = focused(focusPID)
    return focusPID
}
    private func pasteKeyCode() -> CGKeyCode {
        guard let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource()?.takeRetainedValue(),
              let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else {
            return CGKeyCode(kVK_ANSI_V)
        }
        let data = Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data
        let commandState = UInt32((cmdKey >> 8) & 0xFF)
        let keyboardType = UInt32(LMGetKbdType())

        return data.withUnsafeBytes { buffer -> CGKeyCode in
            guard let base = buffer.baseAddress else { return CGKeyCode(kVK_ANSI_V) }
            let layout = base.assumingMemoryBound(to: UCKeyboardLayout.self)
            for code in 0..<128 {
                var deadKeyState: UInt32 = 0
                var chars = [UniChar](repeating: 0, count: 4)
                var length = 0
                let status = UCKeyTranslate(
                    layout, UInt16(code), UInt16(kUCKeyActionDisplay), commandState, keyboardType,
                    OptionBits(kUCKeyTranslateNoDeadKeysBit),
                    &deadKeyState, chars.count, &length, &chars)
                if status == noErr, length == 1, chars[0] == 0x76 || chars[0] == 0x56 { return CGKeyCode(code) }
            }
            return CGKeyCode(kVK_ANSI_V)
        }
    }
@_cdecl("superflow_insert")
public func insertText(_ target: Int32, _ utf8: UnsafePointer<CChar>?) -> Int32 {
    guard let utf8, let text = String(validatingUTF8: utf8), !text.isEmpty,
          target > 0, target == focusPID,
          target != ProcessInfo.processInfo.processIdentifier,
          AXIsProcessTrusted(), !IsSecureEventInputEnabled(),
          NSWorkspace.shared.frontmostApplication?.processIdentifier == target else { return 2 }
    verification = nil
    guard let initial = focusAtStart, let current = focused(target), CFEqual(initial,current) else { return 2 }
    if textAttribute(current, kAXSubroleAttribute) == kAXSecureTextFieldSubrole { return 2 }
    // Only exact selected-range replacement proves delivery; unsupported AX fields remain uncertain.
    var expected: String?
    if let old = textAttribute(current,kAXValueAttribute), old.utf16.count <= 262144 {
        var rawRange: CFTypeRef?
        if AXUIElementCopyAttributeValue(current,kAXSelectedTextRangeAttribute as CFString,&rawRange) == .success,
           let rawRange, CFGetTypeID(rawRange) == AXValueGetTypeID() {
            var range = CFRange()
            let value = rawRange as! AXValue
            if AXValueGetValue(value,.cfRange,&range), range.location >= 0, range.length >= 0,
               range.location <= old.utf16.count, range.length <= old.utf16.count - range.location {
                let result=(old as NSString).replacingCharacters(in:NSRange(location:range.location,length:range.length),with:text)
                if result != old { expected=result }
            }
        }
    }
    let flags = CGEventSource.flagsState(.combinedSessionState)
    guard flags.intersection([.maskCommand,.maskAlternate,.maskControl,.maskShift,.maskSecondaryFn]).isEmpty else { return 2 }
    pendingRestore?()
    pendingRestore = nil
    // Snapshot every representation or refuse to touch the user's clipboard.
    let board = NSPasteboard.general
    let baseline = board.changeCount
    var saved: [[(NSPasteboard.PasteboardType, Data)]] = []
    var bytes = 0
    for item in board.pasteboardItems ?? [] {
        var values: [(NSPasteboard.PasteboardType, Data)] = []
        for type in item.types {
            guard let data = item.data(forType: type) else { return 2 }
            bytes += data.count
            guard bytes <= 64 * 1024 * 1024 else { return 2 }
            values.append((type, data))
        }
        saved.append(values)
    }
    let key = pasteKeyCode()
    guard baseline == board.changeCount,
          let source = CGEventSource(stateID: .combinedSessionState),
          let down = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: true),
          let up = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: false) else { return 2 }
    // Resolve the current command layer, including Dvorak-QWERTY command layouts.
    down.flags = .maskCommand; up.flags = .maskCommand
    func restore(_ count: Int) {
        guard board.changeCount == count else { return }
        board.clearContents()
        let items = saved.map { values -> NSPasteboardItem in
            let item = NSPasteboardItem()
            for (type,data) in values { item.setData(data, forType: type) }
            return item
        }
        if !items.isEmpty { _ = board.writeObjects(items) }
    }
    board.clearContents()
    guard board.setString(text, forType: .string) else { restore(board.changeCount); return 3 }
    let ownChange = board.changeCount
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == target, !IsSecureEventInputEnabled(), let lastFocus=focused(target), CFEqual(current,lastFocus), textAttribute(lastFocus,kAXSubroleAttribute) != kAXSecureTextFieldSubrole else { restore(ownChange); return 2 }
    if let expected {verification=(target,current,expected)}
    down.postToPid(target); up.postToPid(target)
    restoreGeneration &+= 1
    let generation = restoreGeneration
    pendingRestore = { restore(ownChange) }
    DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) {
        guard generation == restoreGeneration else { return }
        pendingRestore?()
        pendingRestore = nil
    }
    // A successfully posted chord is not proof of delivery. Never retry it.
    return 1
}

@_cdecl("superflow_verify_insert")
public func verifyInsert() -> Int32 {
    defer {verification=nil}
    guard let record=verification, AXIsProcessTrusted(), !IsSecureEventInputEnabled(),
          NSWorkspace.shared.frontmostApplication?.processIdentifier == record.pid,
          let current=focused(record.pid), CFEqual(current,record.element),
          textAttribute(current,kAXSubroleAttribute) != kAXSecureTextFieldSubrole,
          textAttribute(current,kAXValueAttribute) == record.expected else {return 0}
    return 1
}

private final class PixelNotchView: NSView {
    var amplitude: CGFloat = 0
    var phase = 0
    var hardwareInset: CGFloat = 0
    override var isFlipped: Bool { true }
    override func draw(_ dirtyRect: NSRect) {
        NSColor.black.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 14, yRadius: 14).fill()
        let centerY = hardwareInset + (bounds.height - hardwareInset)/2
        let count = 13
        let width: CGFloat = 3
        let pitch: CGFloat = 5
        let start = bounds.maxX - 16 - CGFloat(count - 1) * pitch - width
        NSColor(calibratedRed: 0.33, green: 0.60, blue: 1, alpha: 1).setFill()
        for i in 0..<count {
            let envelope = 0.3 + 0.7 * sin(CGFloat(i) / CGFloat(count - 1) * .pi)
            let h = max(1, min(5, Int(amplitude * 28 * envelope)))
            for j in 0..<h {
                let y = centerY + (CGFloat(j) - CGFloat(h - 1)/2) * pitch
                NSBezierPath(rect: NSRect(x: floor(start + CGFloat(i)*pitch), y: floor(y), width: width, height: width)).fill()
            }
        }
        let text = phase == 1 ? "Listening" : phase == 2 ? "Processing" : phase == 3 ? "Saved" : "Review"
        let font = NSFont.systemFont(ofSize: 13, weight: .medium)
        (text as NSString).draw(at: NSPoint(x: 12,y: centerY-7),withAttributes:[.font:font,.foregroundColor:NSColor.white])
    }
}
private final class QuietPanel: NSPanel {
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
}
@_cdecl("superflow_notch")
public func updateNotch(_ phase: Int32, _ level: Float) {
    if phase == 0 { notch?.orderOut(nil); captureScreen=nil; previousNotchPhase=0;notchGeneration &+= 1;return }
    if phase >= 3 && phase == previousNotchPhase && notch?.isVisible == false {return}
    if captureScreen == nil || (phase == 1 && previousNotchPhase != 1) {captureScreen=NSScreen.screens.first(where: { NSMouseInRect(NSEvent.mouseLocation,$0.frame,false) }) ?? NSScreen.main}
    guard let screen = captureScreen else {return}
    let changed=phase != previousNotchPhase
    previousNotchPhase=phase
    if changed {notchGeneration &+= 1}
    let hasNotch = screen.safeAreaInsets.top > 0
    let gap = hasNotch ? screen.frame.width - (screen.auxiliaryTopLeftArea?.width ?? 0) - (screen.auxiliaryTopRightArea?.width ?? 0) : 0
    let width = max(240, min(400, gap + 120))
    let height = max(36, screen.safeAreaInsets.top + 34)
    let frame = NSRect(x: screen.frame.midX-width/2,y:screen.frame.maxY-height-(hasNotch ? 0 : 6),width:width,height:height)
    if notch == nil {
        let panel = QuietPanel(contentRect: frame,styleMask:[.borderless,.nonactivatingPanel],backing:.buffered,defer:false)
        panel.isOpaque=false;panel.backgroundColor = .clear;panel.hasShadow=false;panel.hidesOnDeactivate=false
        panel.level = NSWindow.Level(rawValue:NSWindow.Level.mainMenu.rawValue+3)
        panel.collectionBehavior=[.canJoinAllSpaces,.fullScreenAuxiliary,.stationary,.ignoresCycle]
        panel.ignoresMouseEvents=true
        let view=PixelNotchView(frame:NSRect(origin:.zero,size:frame.size));view.autoresizingMask=[.width,.height]
        panel.contentView=view;notch=panel;notchView=view
    }
    if notch?.frame != frame {notch?.setFrame(frame,display:false)};notchView?.phase=Int(phase)
    notchView?.hardwareInset=screen.safeAreaInsets.top
    notchView?.amplitude=CGFloat(max(0,min(1,level)));notchView?.needsDisplay=true
    if notch?.isVisible != true {notch?.orderFrontRegardless()}
    if changed && phase >= 3 {
        let generation=notchGeneration
        DispatchQueue.main.asyncAfter(deadline:.now() + (phase == 4 ? 4.0 : 1.6)) {
            guard generation == notchGeneration else {return};notch?.orderOut(nil);captureScreen=nil
        }
    }
}
@_cdecl("superflow_install_hotkey")
public func installHotkey(_ callback: @escaping @convention(c) (Int32, Int32) -> Void) -> Int32 {
    guard CGPreflightListenEventAccess(), IOHIDCheckAccess(kIOHIDRequestTypeListenEvent) == kIOHIDAccessTypeGranted else { return 0 }
    if let hotkeyMonitor { NSEvent.removeMonitor(hotkeyMonitor) }
    if let localMonitor { NSEvent.removeMonitor(localMonitor) }
    hotkeyMonitor = nil; localMonitor = nil; keyHeld = false
    let handler: (NSEvent) -> Void = { event in
        guard event.keyCode == 49 else { return }
        let modifiers = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if event.type == .keyDown && modifiers.contains([.control,.option]) && !event.isARepeat && !keyHeld {
            keyHeld = true;callback(1,currentTarget())
        } else if event.type == .keyUp && keyHeld { keyHeld=false;callback(0,0) }
    }
    hotkeyMonitor = NSEvent.addGlobalMonitorForEvents(matching:[.keyDown,.keyUp],handler:handler)
    localMonitor = NSEvent.addLocalMonitorForEvents(matching:[.keyDown,.keyUp]) { event in
        handler(event);return event
    }
    return hotkeyMonitor == nil ? 0 : 1
}

import AVFoundation
private var playback: AVAudioPlayer?
@_cdecl("superflow_play")
public func playAudio(_ path: UnsafePointer<CChar>?) -> Int32 {
    guard let path, let value = String(validatingUTF8:path) else { return 0 }
    do {
        playback?.stop()
        let player = try AVAudioPlayer(contentsOf:URL(fileURLWithPath:value))
        playback=player
        return player.play() ? 1 : 0
    } catch { return 0 }
}
@_cdecl("superflow_copy")
public func copyText(_ text: UnsafePointer<CChar>?) -> Int32 {
    guard let text, let value=String(validatingUTF8:text) else {return 0}
    pendingRestore?();pendingRestore=nil
    let board=NSPasteboard.general
    board.clearContents()
    return board.setString(value,forType:.string) ? 1 : 0
}
