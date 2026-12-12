import AppKit
import AVFoundation
import ApplicationServices
import IOKit.hid
import Foundation
import CoreGraphics
import Carbon.HIToolbox

// Do not derive TCC denial from persisted prompt history. AX exposes trusted
// versus untrusted, not the user's historical grant/deny choice.
@_cdecl("superflow_permission_status")
public func permissionStatus(_ kind: Int32) -> Int32 {
    switch kind {
    case 0:
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: return 1
        case .notDetermined: return 0
        case .denied: return 2
        case .restricted: return 5
        @unknown default: return 3
        }
    case 1: return AXIsProcessTrusted() ? 1 : 4
    case 2:
        let cg = CGPreflightListenEventAccess()
        let hid = IOHIDCheckAccess(kIOHIDRequestTypeListenEvent)
        if cg && hid == kIOHIDAccessTypeGranted { return 1 }
        if cg || hid == kIOHIDAccessTypeGranted { return 6 }
        if hid == kIOHIDAccessTypeDenied { return 2 }
        if hid == kIOHIDAccessTypeUnknown { return 0 }
        return 3
    default: return 3
    }
}

private var microphoneRequestInFlight = false
// Called on AppKit's main thread. Return whether the request was initiated,
// not whether the user granted it. The caller re-reads the live frameworks.
@_cdecl("superflow_request_permission")
public func requestPermission(_ kind: Int32, _ settings: Int32) -> Int32 {
    guard (0...2).contains(kind) else { return 0 }
    let status = permissionStatus(kind)
    if status == 1 { return 1 }
    if status == 5 { return 0 }
    if settings == 0 && status == 0 && kind == 0 {
        if microphoneRequestInFlight { return 1 }
        microphoneRequestInFlight = true
        AVCaptureDevice.requestAccess(for: .audio) { _ in
            DispatchQueue.main.async { microphoneRequestInFlight = false }
        }
        return 1
    }
    if settings == 0 && status == 0 && kind == 2 {
        _ = CGRequestListenEventAccess()
        if permissionStatus(kind) == 1 { return 1 }
    }
    let pane: String
    switch kind {
    case 0: pane = "Privacy_Microphone"
    case 1: pane = "Privacy_Accessibility"
    default: pane = "Privacy_ListenEvent"
    }
    guard let url = URL(string:"x-apple.systempreferences:com.apple.preference.security?" + pane) else { return 0 }
    return NSWorkspace.shared.open(url) ? 1 : 0
}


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
          let value,
          CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
    return unsafeBitCast(value, to: AXUIElement.self)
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
           let rawRange,
           CFGetTypeID(rawRange) == AXValueGetTypeID() {
            var range = CFRange()
            let value = unsafeBitCast(rawRange, to: AXValue.self)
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

// Same native material configuration as Lumen's FrostView.
private final class NotchGlass: NSVisualEffectView {
    override init(frame: NSRect) {
        super.init(frame:frame)
        material = .popover
        blendingMode = .behindWindow
        state = .active
        isEmphasized = false
        appearance = NSAppearance(named:.darkAqua)
        wantsLayer = true
        layer?.cornerRadius = 20
        layer?.masksToBounds = true
    }
    required init?(coder: NSCoder) { return nil }
}
private final class PixelNotchView: NSView {
    var amplitude: CGFloat = 0
    var phase = 0
    var hardwareInset: CGFloat = 0
    var milestone: Int = 0
    private var shown: CGFloat = 0
    private var trail = [CGFloat](repeating:0,count:8)
    private var timer: Timer?
    private let topEdge=NSGradient(starting:NSColor.white.withAlphaComponent(0.08),ending:NSColor.clear)
    private let bottomEdge=NSGradient(starting:NSColor.clear,ending:NSColor.black.withAlphaComponent(0.35))
    // Same nine-cell product grid as web/icons.js. Draw only a static glyph for non-recording states.
    private static let stateGlyphs: [String:[String]] = [
        "milestone": ["001111100","011000110","110000011","110111011","110000011","110111011","110000011","011111110","001111100" ],
        "attention": ["001111100","011000110","110010011","100010001","100010001","100000001","110010011","011000110","001111100" ],
        "complete": ["001111100","011000110","110000011","100000101","100101001","100010001","110000011","011000110","001111100" ],
        "processing": ["000000000","000000000","000000000","110110011","110110011","000000000","000000000","000000000","000000000" ],
        "microphone": ["000111000","001111100","001111100","101111101","101111101","100000001","011111110","000010000","001111100" ],
        "mark": ["000000000","000101000","000101000","010101010","010101010","010101010","000101000","000101000","000000000" ]
    ]
    private func drawStateGlyph(_ name:String, x:CGFloat, y:CGFloat, scale:CGFloat) {
        guard let rows=Self.stateGlyphs[name] else{return}
        let color = name == "attention" ? NSColor(srgbRed:1,green:0.64,blue:0.69,alpha:1) : NSColor(srgbRed:0.58,green:0.77,blue:0.99,alpha:1)
        color.setFill()
        let path=NSBezierPath()
        for (row,line) in rows.enumerated(){for (col,cell) in line.enumerated() where cell == "1" {
            path.appendRect(NSRect(x:((x+CGFloat(col)*2)*scale).rounded()/scale,y:((y+CGFloat(row)*2)*scale).rounded()/scale,width:2,height:2))
        }}
        path.fill()
    }
    override var isFlipped: Bool { true }
    func update(phase:Int,level:CGFloat) {
        self.phase=phase;amplitude=phase == 1 ? level : 0
        if phase != 1 {stop();needsDisplay=true;return}
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {shown=amplitude;trail=[CGFloat](repeating:shown,count:8);timer?.invalidate();timer=nil;needsDisplay=true;return}
        if timer == nil {
            let tick=Timer(timeInterval:1.0/60.0,repeats:true){[weak self] _ in self?.advance()}
            timer=tick;RunLoop.main.add(tick,forMode:.common)
        }
    }
    func stop(){timer?.invalidate();timer=nil;shown=0;amplitude=0;trail=[CGFloat](repeating:0,count:8)}
    private func advance(){
        shown += (amplitude-shown)*(amplitude>shown ? 0.61 : 0.24)
        if shown<0.001 {shown=0}
        trail.removeLast();trail.insert(shown,at:0);needsDisplay=true
        if shown == 0 && amplitude == 0 && trail.allSatisfy({$0 == 0}) {timer?.invalidate();timer=nil}
    }
    override func draw(_ dirtyRect:NSRect){
        if NSWorkspace.shared.accessibilityDisplayShouldReduceTransparency {
            NSColor.black.setFill();NSBezierPath(roundedRect:bounds,xRadius:20,yRadius:20).fill()
        }
        // Inset lighting clipped to the panel: no outline or external shadow.
        NSGraphicsContext.saveGraphicsState()
        NSBezierPath(roundedRect:bounds,xRadius:20,yRadius:20).addClip()
        topEdge?.draw(in:NSRect(x:0,y:0,width:bounds.width,height:8),angle:90)
        bottomEdge?.draw(in:NSRect(x:0,y:bounds.height-10,width:bounds.width,height:10),angle:90)
        NSGraphicsContext.restoreGraphicsState()
        let centerY=hardwareInset+(bounds.height-hardwareInset)/2
        let count=15, pixel:CGFloat=2, pitch:CGFloat=3
        let start=bounds.maxX-12-CGFloat(count-1)*pitch-pixel
        let scale=window?.backingScaleFactor ?? 1
        func snap(_ n:CGFloat)->CGFloat{(n*scale).rounded()/scale}
        if phase == 1 { for i in 0..<count{
            let distance=abs(i-count/2),value=distance == 0 ? shown : trail[distance-1]
            let half=min(4,max(0,Int((sqrt(value)*6).rounded())))
            for y in -half...half{
                let depth = half == 0 ? 0 : CGFloat(abs(y))/CGFloat(half)
                let rgb: (CGFloat,CGFloat,CGFloat)=half == 0 ? (33,89,226) : depth >= 1 ? (239,246,255) : depth >= 0.75 ? (219,234,254) : depth >= 0.5 ? (37,99,235) : depth >= 0.25 ? (48,115,241) : (59,130,246)
                NSColor(srgbRed:rgb.0/255,green:rgb.1/255,blue:rgb.2/255,alpha:1).setFill()
                NSBezierPath(rect:NSRect(x:snap(start+CGFloat(i)*pitch),y:snap(centerY+CGFloat(y)*pitch-pixel/2),width:pixel,height:pixel)).fill()
            }
        }
        } else {
            let name=phase == 7 ? "milestone" : phase == 4 ? "attention" : phase == 3 ? "complete" : phase == 2 ? "processing" : phase == 5 ? "microphone" : "mark"
            drawStateGlyph(name,x:12,y:centerY-9,scale:scale)
        }
        let text=phase == 7 ? "\(milestone.formatted()) words" : phase == 1 ? "Listening" : phase == 2 ? "Processing" : phase == 3 ? "Saved" : phase == 5 ? "Starting" : phase == 6 ? "No speech" : "Needs you"
        (text as NSString).draw(at:NSPoint(x:phase == 1 ? 12 : 38,y:centerY-7),withAttributes:[.font:NSFont.systemFont(ofSize:12,weight:.medium),.foregroundColor:NSColor.white])
    }
}
private final class QuietPanel: NSPanel {
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
}
@_cdecl("superflow_notch")
public func updateNotch(_ phase: Int32, _ level: Float) {
    if phase == 0 { notchView?.stop();notch?.orderOut(nil); captureScreen=nil; previousNotchPhase=0;notchGeneration &+= 1;return }
    if [3,4,6,7].contains(phase) && phase == previousNotchPhase && notch?.isVisible == false {return}
    if captureScreen == nil || (phase == 1 && previousNotchPhase != 1) {captureScreen=NSScreen.screens.first(where: { NSMouseInRect(NSEvent.mouseLocation,$0.frame,false) }) ?? NSScreen.main}
    guard let screen = captureScreen else {return}
    let changed=phase != previousNotchPhase
    previousNotchPhase=phase
    if changed {notchGeneration &+= 1}
    let hasNotch = screen.safeAreaInsets.top > 0
    let gap = hasNotch ? screen.frame.width - (screen.auxiliaryTopLeftArea?.width ?? 0) - (screen.auxiliaryTopRightArea?.width ?? 0) : 0
    let width = max(phase == 7 ? 240 : 164, min(360, gap + ([3,4,6,7].contains(phase) ? 112 : 88)))
    let height = max(32, screen.safeAreaInsets.top + ([3,4,6,7].contains(phase) ? 38 : 30))
    let frame = NSRect(x: screen.frame.midX-width/2,y:screen.frame.maxY-height-(hasNotch ? 0 : 6),width:width,height:height)
    if notch == nil {
        let panel = QuietPanel(contentRect: frame,styleMask:[.borderless,.nonactivatingPanel],backing:.buffered,defer:false)
        panel.isOpaque=false;panel.backgroundColor = .clear;panel.hasShadow=false;panel.hidesOnDeactivate=false
        panel.level = NSWindow.Level(rawValue:NSWindow.Level.mainMenu.rawValue+3)
        panel.collectionBehavior=[.canJoinAllSpaces,.fullScreenAuxiliary,.stationary,.ignoresCycle]
        panel.ignoresMouseEvents=true
        let view=PixelNotchView(frame:NSRect(origin:.zero,size:frame.size));view.autoresizingMask=[.width,.height]
        let glass=NotchGlass(frame:NSRect(origin:.zero,size:frame.size));glass.addSubview(view);panel.contentView=glass;notch=panel;notchView=view
    }
    if notch?.frame != frame {notch?.setFrame(frame,display:false)}
    notchView?.hardwareInset=screen.safeAreaInsets.top
    notchView?.milestone=phase == 7 ? Int(level) : 0
    notchView?.update(phase:Int(phase),level:CGFloat(max(0,min(1,level))))
    if notch?.isVisible != true {notch?.orderFrontRegardless()}
    if changed && [3,4,6,7].contains(phase) {
        let generation=notchGeneration
        DispatchQueue.main.asyncAfter(deadline:.now() + (phase == 4 || phase == 7 ? 5.0 : 2.4)) {
            guard generation == notchGeneration else {return};notchView?.stop();notch?.orderOut(nil);captureScreen=nil
        }
    }
}
@_cdecl("superflow_install_hotkey")
public func installHotkey(_ callback: @escaping @convention(c) (Int32, Int32, Double) -> Void) -> Int32 {
    guard CGPreflightListenEventAccess(), IOHIDCheckAccess(kIOHIDRequestTypeListenEvent) == kIOHIDAccessTypeGranted else { return 0 }
    let handler: (NSEvent) -> Void = { event in
        guard event.keyCode == 49 else { return }
        let modifiers = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if event.type == .keyDown && modifiers.contains([.control,.option]) && !event.isARepeat && !keyHeld {
            // Report handler lateness from the EVENT timestamp (same
            // uptime clock), not handler time, so the Rust pre-roll
            // backtrack can size how much pre-trigger audio to attach.
            let latencyMs = max(0,(ProcessInfo.processInfo.systemUptime - event.timestamp) * 1000)
            keyHeld = true;callback(1,currentTarget(),latencyMs)
        } else if event.type == .keyUp && keyHeld { keyHeld=false;callback(0,0,0) }
    }
    guard let nextHotkeyMonitor = NSEvent.addGlobalMonitorForEvents(matching:[.keyDown,.keyUp],handler:handler) else { return 0 }
    guard let nextLocalMonitor = NSEvent.addLocalMonitorForEvents(matching:[.keyDown,.keyUp],handler:{ event in
        handler(event);return event
    }) else {
        NSEvent.removeMonitor(nextHotkeyMonitor)
        return 0
    }
    if let hotkeyMonitor { NSEvent.removeMonitor(hotkeyMonitor) }
    if let localMonitor { NSEvent.removeMonitor(localMonitor) }
    hotkeyMonitor = nextHotkeyMonitor
    localMonitor = nextLocalMonitor
    keyHeld = false
    return 1
}

import AVFoundation
private var playback: AVAudioPlayer?
private var feedbackPlayer: AVAudioPlayer?
@_cdecl("superflow_feedback")
public func playFeedback(_ bytes: UnsafePointer<UInt8>?, _ length: Int, _ volume: Float) {
    feedbackPlayer?.stop();feedbackPlayer=nil
    guard let bytes,length>0 else{return}
    do {let player=try AVAudioPlayer(data:Data(bytes:bytes,count:length));player.volume=0.65*max(0,min(1,volume));feedbackPlayer=player;if !player.play(){NSLog("Superflow feedback could not play")}}catch{NSLog("Superflow feedback unavailable: %@",error.localizedDescription)}
}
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
