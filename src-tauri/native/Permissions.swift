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
private var settingsOpenInFlight: Set<Int32> = []
private var lastAccessibilityPromptAt: CFTimeInterval = -10

// Open the exact System Settings pane for `kind`, reporting failures through
// the completion handler. The pane URL scheme is undocumented, so a failed
// open falls back to launching the System Settings app itself; the user then
// navigates by hand (the UI notice names the pane). Open attempts are
// coalesced per kind while one is in flight, so rapid clicks open one pane.
private func openSettingsPane(_ kind: Int32) -> Int32 {
    if settingsOpenInFlight.contains(kind) { return 1 }
    let pane: String
    switch kind {
    case 0: pane = "Privacy_Microphone"
    case 1: pane = "Privacy_Accessibility"
    default: pane = "Privacy_ListenEvent"
    }
    settingsOpenInFlight.insert(kind)
    func finish(_ error: Error?) {
        DispatchQueue.main.async {
            settingsOpenInFlight.remove(kind)
            if let error {
                NSLog("Superflow: settings pane %@ failed (%@); opening System Settings", pane, error.localizedDescription)
                _ = openSettingsApp(kind)
            }
            pushPermissions()
        }
    }
    guard let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?" + pane) else {
        settingsOpenInFlight.remove(kind)
        return openSettingsApp(kind)
    }
    NSWorkspace.shared.open(url, configuration: NSWorkspace.OpenConfiguration()) { _, error in finish(error) }
    return 1
}

private func openSettingsApp(_ kind: Int32) -> Int32 {
    let candidates = ["/System/Applications/System Settings.app", "/System/Applications/System Preferences.app"]
    guard let path = candidates.first(where: { FileManager.default.fileExists(atPath: $0) }) else {
        NSLog("Superflow: no System Settings app found")
        settingsOpenInFlight.remove(kind)
        return 0
    }
    if settingsOpenInFlight.contains(kind) { return 1 }
    settingsOpenInFlight.insert(kind)
    NSWorkspace.shared.openApplication(at: URL(fileURLWithPath: path), configuration: NSWorkspace.OpenConfiguration()) { _, error in
        DispatchQueue.main.async {
            settingsOpenInFlight.remove(kind)
            if let error { NSLog("Superflow: System Settings fallback failed: %@", error.localizedDescription) }
            pushPermissions()
        }
    }
    return 1
}

// Explicit user intent only (this entry point is reached from a UI click).
// Prompting is not granting: the return value is the current trust, which
// stays false until the user grants in Settings, so status is re-read from
// the frameworks instead of trusting the prompt outcome.
private func promptAccessibility() {
    let now = ProcessInfo.processInfo.systemUptime
    guard now - lastAccessibilityPromptAt >= 1 else { return }
    lastAccessibilityPromptAt = now
    let options: [CFString: Bool] = [kAXTrustedCheckOptionPrompt.takeUnretainedValue(): true]
    let trusted = AXIsProcessTrustedWithOptions(options as CFDictionary)
    NSLog("Superflow: accessibility prompt requested (trusted=%@)", trusted ? "yes" : "no")
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { pushPermissions() }
}

// Called on AppKit's main thread. Return whether the request was initiated,
// not whether the user granted it. The caller re-reads the live frameworks.
@_cdecl("superflow_request_permission")
public func requestPermission(_ kind: Int32, _ settings: Int32) -> Int32 {
    guard (0...2).contains(kind) else { return 0 }
    let status = permissionStatus(kind)
    if status == 1 { return 1 }
    if status == 5 { return 0 }
    switch kind {
    case 0:
        if settings == 0 && status == 0 {
            if microphoneRequestInFlight { return 1 }
            microphoneRequestInFlight = true
            AVCaptureDevice.requestAccess(for: .audio) { _ in
                DispatchQueue.main.async { microphoneRequestInFlight = false; pushPermissions() }
            }
            return 1
        }
        return openSettingsPane(kind)
    case 1:
        promptAccessibility()
        if settings == 0 { pushPermissions(); return 1 }
        return openSettingsPane(kind)
    default:
        if settings == 0 && status == 0 {
            _ = CGRequestListenEventAccess()
            // The prompt result is only the current state; re-read shortly
            // after, because TCC state can lag the user's answer.
            for delay in [0.3, 1.0] {
                DispatchQueue.main.asyncAfter(deadline: .now() + delay) { pushPermissions() }
            }
            return 1
        }
        return openSettingsPane(kind)
    }
}


private var hotkeyMonitor: Any?
private var localMonitor: Any?
private var focusAtStart: AXUIElement?
private var focusPID: pid_t = 0
private var verification: (pid: pid_t, element: AXUIElement, expected: String)?
private var pendingRestore: (() -> Void)?
private var restoreGeneration: UInt64 = 0
private var notch: NSPanel?
private var notchView: NotchView?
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

// MARK: - Permission push
// TCC has no change callback for these three, so watch every cheap signal that
// precedes a change and re-read the frameworks; Rust drops repeats.
public typealias PermissionCallback = @convention(c) (Int32, Int32, Int32) -> Void
private var permissionCallback: PermissionCallback?
private var permissionTimer: Timer?
private var permissionObservers: [NSObjectProtocol] = []
private var lastPermissions: [Int32] = []

func pushPermissions(force: Bool = false) {
    guard let callback = permissionCallback else { return }
    let now = [permissionStatus(0), permissionStatus(1), permissionStatus(2)]
    guard force || now != lastPermissions else { return }
    lastPermissions = now
    callback(now[0], now[1], now[2])
}

@_cdecl("superflow_watch_permissions")
public func watchPermissions(_ callback: PermissionCallback?, _ fast: Int32) -> Int32 {
    guard let callback else { return 0 }
    permissionCallback = callback
    if permissionObservers.isEmpty {
        // Posted when any app's Accessibility trust changes. AXIsProcessTrusted
        // can lag the notification, so re-read a few times.
        permissionObservers.append(DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name("com.apple.accessibility.api"), object: nil, queue: .main) { _ in
            for delay in [0.0, 0.15, 0.5, 1.2] {
                DispatchQueue.main.asyncAfter(deadline: .now() + delay) { pushPermissions() }
            }
        })
        permissionObservers.append(NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in pushPermissions() })
        permissionObservers.append(NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main) { _ in pushPermissions() })
    }
    permissionTimer?.invalidate()
    permissionTimer = nil
    if fast == 1 {
        // Input Monitoring has no notification at all; 4 Hz only while a
        // permission screen is on screen.
        let timer = Timer(timeInterval: 0.25, repeats: true) { _ in pushPermissions() }
        timer.tolerance = 0.03
        RunLoop.main.add(timer, forMode: .common)
        permissionTimer = timer
    }
    pushPermissions(force: true)
    return 1
}

// MARK: - Notch
// One black shape that grows out of the hardware notch (or a pill at the top
// of notchless screens). The panel frame never changes while shown; all motion
// is drawn by a display-synced loop: spring for open/close, attack/release
// smoothing for the measured level, a centre-out pixel trail for the wave.

private struct Spring {
    var value: CGFloat
    var velocity: CGFloat = 0
    var target: CGFloat
    init(_ v: CGFloat) { value = v; target = v }
    // Damping ratio 0.86: one barely visible overshoot, settles in ~300 ms.
    mutating func step(_ dt: CGFloat, response: CGFloat = 0.30, damping: CGFloat = 0.86) {
        let omega = 2 * CGFloat.pi / response
        let force = -omega * omega * (value - target) - 2 * damping * omega * velocity
        velocity += force * dt
        value += velocity * dt
        if abs(value - target) < 0.0005 && abs(velocity) < 0.002 { value = target; velocity = 0 }
    }
    var settled: Bool { value == target && velocity == 0 }
    mutating func snap() { value = target; velocity = 0 }
}

private let glyphRows: [String: [String]] = [
    "milestone": ["001111100","011000110","110000011","110111011","110000011","110111011","110000011","011111110","001111100"],
    "attention": ["001111100","011000110","110010011","100010001","100010001","100000001","110010011","011000110","001111100"],
    "complete": ["001111100","011000110","110000011","100000101","100101001","100010001","110000011","011000110","001111100"],
    "microphone": ["000111000","001111100","001111100","101111101","101111101","100000001","011111110","000010000","001111100"],
    "mark": ["000000000","000101000","000101000","010101010","010101010","010101010","000101000","000101000","000000000"],
    "hold": ["000000000","011111110","010000010","010111010","010111010","010000010","011111110","000000000","000000000"],
    "handsFree": ["001111100","011000110","010000010","111111111","111101111","111101111","111111111","111111111","000000000"],
]

private final class NotchView: NSView {
    // Model, written by updateNotch / superflow_notch_mode.
    var phase: Int32 = 0
    var mode: Int32 = 0
    var milestone = 0
    var level: CGFloat = 0
    var hasNotch = false
    var notchWidth: CGFloat = 0
    var barHeight: CGFloat = 32
    var onClosed: (() -> Void)?

    static let wing: CGFloat = 96
    private var openness = Spring(0)
    private var shown: CGFloat = 0
    private var trail = [CGFloat](repeating: 0, count: 7)
    private var shiftClock: CGFloat = 0
    private var busyClock: CGFloat = 0
    private var label = ""
    private var previousLabel = ""
    private var labelFade: CGFloat = 1
    private var glyph = ""
    private var lastTime: CFTimeInterval = 0
    private var link: AnyObject?
    private var timer: Timer?
    private var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

    override var isFlipped: Bool { true }
    override var isOpaque: Bool { false }

    func show() {
        openness.target = 1
        if reduceMotion { openness.snap() }
        refreshLabel()
        start()
    }
    func hide() {
        openness.target = 0
        level = 0
        if reduceMotion { openness.snap() }
        start()
    }
    func refreshLabel() {
        let next: String
        switch phase {
        case 1: next = mode == 2 ? "Hands-free" : mode == 1 ? "Hold to talk" : "Listening"
        case 2: next = "Processing"
        case 3: next = "Saved"
        case 4: next = "Needs you"
        case 5: next = "Starting"
        case 6: next = "No speech"
        case 7: next = "\(milestone.formatted()) words"
        default: next = label
        }
        glyph = phase == 7 ? "milestone" : phase == 4 ? "attention" : phase == 3 ? "complete"
            : phase == 5 ? "microphone" : phase == 6 ? "mark" : ""
        if next != label {
            previousLabel = label
            label = next
            labelFade = reduceMotion || openness.value < 0.05 ? 1 : 0
            start()
        }
    }

    // MARK: frame loop
    private func start() {
        guard link == nil && timer == nil else { return }
        lastTime = 0
        if #available(macOS 14.0, *) {
            let displayLink = self.displayLink(target: self, selector: #selector(onDisplayLink(_:)))
            displayLink.add(to: .main, forMode: .common)
            link = displayLink
        } else {
            let fallback = Timer(timeInterval: 1.0 / 60.0, repeats: true) { [weak self] _ in
                self?.advance(CACurrentMediaTime())
            }
            RunLoop.main.add(fallback, forMode: .common)
            timer = fallback
        }
    }
    private func stopLoop() {
        if #available(macOS 14.0, *) { (link as? CADisplayLink)?.invalidate() }
        link = nil
        timer?.invalidate()
        timer = nil
    }
    @available(macOS 14.0, *)
    @objc private func onDisplayLink(_ displayLink: CADisplayLink) { advance(displayLink.targetTimestamp) }

    private func advance(_ now: CFTimeInterval) {
        let elapsed: CFTimeInterval = lastTime == 0 ? 1.0 / 60.0 : now - lastTime
        let bounded: CFTimeInterval = min(1.0 / 20.0, max(1.0 / 240.0, elapsed))
        let dt = CGFloat(bounded)
        lastTime = now
        if reduceMotion { openness.snap() } else { openness.step(dt) }
        // Level: fast attack, slower release, measured target only.
        let target: CGFloat = phase == 1 ? max(0, min(1, level)) : 0
        let tau: CGFloat = target > shown ? 0.028 : 0.14
        let blend: CGFloat = 1 - exp(-dt / tau)
        shown += (target - shown) * blend
        if shown < 0.002 && target == 0 { shown = 0 }
        shiftClock += dt
        if shiftClock >= 0.045 {
            shiftClock = shiftClock.truncatingRemainder(dividingBy: 0.045)
            trail.removeLast()
            trail.insert(shown, at: 0)
        }
        if reduceMotion { trail = [CGFloat](repeating: shown, count: trail.count) }
        busyClock += dt
        labelFade = min(1, labelFade + dt / 0.16)
        needsDisplay = true
        let idle = openness.settled && labelFade >= 1 && shown == 0 && trail.allSatisfy { $0 == 0 }
            && phase != 2 && phase != 1
        if openness.target == 0 && openness.value <= 0.001 {
            stopLoop()
            onClosed?()
        } else if idle {
            stopLoop()
        }
    }

    // MARK: drawing
    override func draw(_ dirtyRect: NSRect) {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        let scale = window?.backingScaleFactor ?? 2
        func snap(_ v: CGFloat) -> CGFloat { (v * scale).rounded() / scale }
        let open = max(0, openness.value)
        let centerX = bounds.midX
        let height = barHeight
        let base = hasNotch ? notchWidth : 0
        let wing = Self.wing * open
        let width = snap(base + wing * 2 + (hasNotch ? 0 : 24 * open))
        guard width > 1 else { return }
        let rect = NSRect(x: snap(centerX - width / 2), y: 0, width: width, height: height)
        let radius = min(hasNotch ? 10 : height / 2, width / 2)
        let shape = NSBezierPath()
        if hasNotch {
            // Square top flush with the bezel; rounded bottom like the hardware notch.
            shape.move(to: NSPoint(x: rect.minX, y: rect.minY))
            shape.line(to: NSPoint(x: rect.maxX, y: rect.minY))
            shape.line(to: NSPoint(x: rect.maxX, y: rect.maxY - radius))
            shape.appendArc(withCenter: NSPoint(x: rect.maxX - radius, y: rect.maxY - radius), radius: radius, startAngle: 0, endAngle: 90)
            shape.line(to: NSPoint(x: rect.minX + radius, y: rect.maxY))
            shape.appendArc(withCenter: NSPoint(x: rect.minX + radius, y: rect.maxY - radius), radius: radius, startAngle: 90, endAngle: 180)
            shape.close()
        } else {
            shape.appendRoundedRect(rect, xRadius: radius, yRadius: radius)
        }
        NSColor.black.withAlphaComponent(hasNotch ? 1 : min(1, open * 1.4)).setFill()
        shape.fill()

        // Content fades in only once the shape has mostly opened.
        let alpha = max(0, min(1, (open - 0.55) / 0.35))
        guard alpha > 0.01 else { return }
        context.saveGState()
        shape.addClip()
        let midY = height / 2
        let leftEdge = rect.minX + (hasNotch ? 0 : 12 * open) + 14
        let rightEdge = rect.maxX - (hasNotch ? 0 : 12 * open) - 14

        // Left wing: optional mode glyph + label (cross-faded on change).
        var textX = leftEdge
        if phase == 1 && mode != 0 {
            drawGlyph(mode == 2 ? "handsFree" : "hold", x: leftEdge, centerY: midY, cell: 1.5,
                      color: NSColor(srgbRed: 0.58, green: 0.77, blue: 0.99, alpha: alpha), scale: scale)
            textX += 19
        }
        let font = NSFont.systemFont(ofSize: 11, weight: .medium)
        func drawLabel(_ text: String, _ a: CGFloat) {
            guard a > 0.01, !text.isEmpty else { return }
            let ink = phase == 4 ? NSColor(srgbRed: 0.97, green: 0.44, blue: 0.44, alpha: a)
                : NSColor(srgbRed: 0.95, green: 0.95, blue: 0.95, alpha: a)
            let size = (text as NSString).size(withAttributes: [.font: font])
            (text as NSString).draw(at: NSPoint(x: snap(textX), y: snap(midY - size.height / 2)),
                                    withAttributes: [.font: font, .foregroundColor: ink])
        }
        drawLabel(previousLabel, alpha * (1 - labelFade))
        drawLabel(label, alpha * labelFade)

        // Right wing: live pixel wave while recording, else the state glyph.
        if phase == 1 {
            drawWave(rightEdge: rightEdge, centerY: midY, alpha: alpha, scale: scale)
        } else if phase == 2 {
            // Three cells stepping left to right: work in progress, not a fake meter.
            let step = Int(busyClock / 0.18) % 4
            for i in 0..<3 {
                let lit = reduceMotion ? true : i < step
                NSColor(srgbRed: 0.15, green: 0.39, blue: 0.92, alpha: alpha * (lit ? 1 : 0.35)).setFill()
                NSRect(x: snap(rightEdge - 18 + CGFloat(i) * 6), y: snap(midY - 2), width: 4, height: 4).fill()
            }
        } else if !glyph.isEmpty {
            let color = phase == 4 ? NSColor(srgbRed: 0.97, green: 0.44, blue: 0.44, alpha: alpha)
                : NSColor(srgbRed: 0.58, green: 0.77, blue: 0.99, alpha: alpha)
            drawGlyph(glyph, x: rightEdge - 18, centerY: midY, cell: 2, color: color, scale: scale)
        }
        context.restoreGState()
    }

    private func drawGlyph(_ name: String, x: CGFloat, centerY: CGFloat, cell: CGFloat, color: NSColor, scale: CGFloat) {
        guard let rows = glyphRows[name] else { return }
        color.setFill()
        let top = ((centerY - cell * 4.5) * scale).rounded() / scale
        let left = (x * scale).rounded() / scale
        let size = (cell * scale).rounded() / scale
        for (row, line) in rows.enumerated() {
            for (column, bit) in line.enumerated() where bit == "1" {
                NSRect(x: left + CGFloat(column) * size, y: top + CGFloat(row) * size, width: size, height: size).fill()
            }
        }
    }

    private func drawWave(rightEdge: CGFloat, centerY: CGFloat, alpha: CGFloat, scale: CGFloat) {
        let columns = trail.count * 2 + 1
        let pixel: CGFloat = 2, pitch: CGFloat = 3
        let maxHalf = max(1, min(4, Int((barHeight - 8) / (2 * pitch))))
        let start = rightEdge - CGFloat(columns - 1) * pitch - pixel
        func snap(_ v: CGFloat) -> CGFloat { (v * scale).rounded() / scale }
        for i in 0..<columns {
            let distance = abs(i - columns / 2)
            let value = distance == 0 ? shown : trail[distance - 1]
            let taper = 0.45 + 0.55 * cos(CGFloat(distance) / CGFloat(columns / 2) * .pi / 2)
            let half = min(maxHalf, max(0, Int((sqrt(value) * CGFloat(maxHalf) * 1.9 * taper).rounded())))
            for y in -half...half {
                let depth = half == 0 ? 0 : CGFloat(abs(y)) / CGFloat(half)
                // Blue 650 ramp: quiet rows deep blue, loud tips light.
                let rgb: (CGFloat, CGFloat, CGFloat) = half == 0 ? (0.12, 0.25, 0.62)
                    : depth >= 1 ? (0.75, 0.86, 1.0) : depth >= 0.5 ? (0.38, 0.65, 0.98) : (0.15, 0.39, 0.92)
                NSColor(srgbRed: rgb.0, green: rgb.1, blue: rgb.2, alpha: alpha).setFill()
                NSRect(x: snap(start + CGFloat(i) * pitch), y: snap(centerY + CGFloat(y) * pitch - pixel / 2),
                       width: pixel, height: pixel).fill()
            }
        }
    }
}

private final class QuietPanel: NSPanel {
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
}

private func layoutNotch(on screen: NSScreen) {
    let hasNotch = screen.safeAreaInsets.top > 0
    let gap = hasNotch ? screen.frame.width - (screen.auxiliaryTopLeftArea?.width ?? 0) - (screen.auxiliaryTopRightArea?.width ?? 0) : 0
    let barHeight = hasNotch ? screen.safeAreaInsets.top : 30
    let width = gap + NotchView.wing * 2 + 48
    let frame = NSRect(x: (screen.frame.midX - width / 2).rounded(), y: screen.frame.maxY - barHeight - (hasNotch ? 0 : 4),
                       width: width.rounded(), height: barHeight)
    if notch == nil {
        let panel = QuietPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.hidesOnDeactivate = false
        panel.level = NSWindow.Level(rawValue: NSWindow.Level.mainMenu.rawValue + 3)
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        panel.ignoresMouseEvents = true
        let view = NotchView(frame: NSRect(origin: .zero, size: frame.size))
        view.autoresizingMask = [.width, .height]
        view.wantsLayer = true
        view.layerContentsRedrawPolicy = .onSetNeedsDisplay
        view.onClosed = { notch?.orderOut(nil); captureScreen = nil }
        panel.contentView = view
        notch = panel
        notchView = view
    }
    if notch?.frame != frame { notch?.setFrame(frame, display: false) }
    notchView?.hasNotch = hasNotch
    notchView?.notchWidth = gap
    notchView?.barHeight = barHeight
}

/// Shortcut mode from Rust: 0 none (in-app record), 1 hold, 2 hands-free.
private var notchMode: Int32 = 0
@_cdecl("superflow_notch_mode")
public func updateNotchMode(_ mode: Int32) {
    notchMode = mode
    guard let view = notchView, view.mode != mode else { return }
    view.mode = mode
    view.refreshLabel()
}

@_cdecl("superflow_notch")
public func updateNotch(_ phase: Int32, _ level: Float) {
    if phase == 0 {
        notchView?.phase = 0
        notchView?.hide()
        previousNotchPhase = 0
        notchGeneration &+= 1
        return
    }
    let terminal = [3, 4, 6, 7].contains(phase)
    if terminal && phase == previousNotchPhase && notch?.isVisible == false { return }
    if captureScreen == nil || (phase == 1 && previousNotchPhase != 1) {
        captureScreen = NSScreen.screens.first(where: { NSMouseInRect(NSEvent.mouseLocation, $0.frame, false) }) ?? NSScreen.main
    }
    guard let screen = captureScreen else { return }
    let changed = phase != previousNotchPhase
    previousNotchPhase = phase
    if changed { notchGeneration &+= 1 }
    if notch?.isVisible != true || notch?.screen != screen { layoutNotch(on: screen) }
    guard let view = notchView else { return }
    view.phase = phase
    view.mode = notchMode
    view.milestone = phase == 7 ? Int(level) : 0
    view.level = phase == 1 ? CGFloat(max(0, min(1, level))) : 0
    if notch?.isVisible != true { notch?.orderFrontRegardless() }
    view.show()
    if changed && terminal {
        let generation = notchGeneration
        DispatchQueue.main.asyncAfter(deadline: .now() + (phase == 4 || phase == 7 ? 5.0 : 2.4)) {
            guard generation == notchGeneration else { return }
            notchView?.hide()
        }
    }
}

@_cdecl("superflow_install_hotkey")
public func installHotkey(_ callback: @escaping @convention(c) (Int32, Int32, Double) -> Void) -> Int32 {
    guard CGPreflightListenEventAccess(), IOHIDCheckAccess(kIOHIDRequestTypeListenEvent) == kIOHIDAccessTypeGranted else { return 0 }
    let handler: (NSEvent) -> Void = { event in
        if event.keyCode == 53 && event.type == .keyDown && !event.isARepeat {
            callback(2, 0, 0)
            return
        }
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
