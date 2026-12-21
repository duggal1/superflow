import AppKit
import MetalKit
import SwiftUI

enum MetalMode: Int {
    case dither = 0
    case progress = 1
}

struct MetalCanvas: NSViewRepresentable {
    var mode: MetalMode = .dither
    var progress: Double = 0

    func makeCoordinator() -> Coordinator { Coordinator(mode: mode, progress: progress) }

    func makeNSView(context: Context) -> SurfaceMetalView {
        let view = SurfaceMetalView(frame: .zero, device: MTLCreateSystemDefaultDevice())
        view.colorPixelFormat = .bgra8Unorm
        view.colorspace = CGColorSpace(name: CGColorSpace.sRGB)
        view.clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
        view.framebufferOnly = true
        view.autoResizeDrawable = true
        view.preferredFramesPerSecond = 60
        view.enableSetNeedsDisplay = false
        view.isPaused = false
        view.layer?.isOpaque = false
        view.layer?.backgroundColor = NSColor.clear.cgColor

        context.coordinator.attach(view)
        view.delegate = context.coordinator.renderer
        view.onPointer = { [weak renderer = context.coordinator.renderer] point in
            renderer?.pointer = point
        }
        return view
    }

    func updateNSView(_ nsView: SurfaceMetalView, context: Context) {
        context.coordinator.set(mode: mode, progress: progress)
    }

    final class Coordinator {
        let renderer: ShaderRenderer?

        init(mode: MetalMode, progress: Double) {
            renderer = ShaderRenderer()
            set(mode: mode, progress: progress)
        }

        func attach(_ view: SurfaceMetalView) {
            guard let renderer else { return }
            renderer.view = view
            view.onOcclusionChange = { [weak view] visible in
                guard let view else { return }
                view.isPaused = !visible
            }
        }

        func set(mode: MetalMode, progress: Double) {
            renderer?.mode = mode
            renderer?.targetProgress = Float(min(1, max(0, progress)))
        }
    }
}

final class SurfaceMetalView: MTKView {
    var onPointer: ((CGPoint) -> Void)?
    var onOcclusionChange: ((Bool) -> Void)?

    private var tracking: NSTrackingArea?
    private var occlusionObserver: NSObjectProtocol?

    override var isOpaque: Bool { false }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if let occlusionObserver {
            NotificationCenter.default.removeObserver(occlusionObserver)
            self.occlusionObserver = nil
        }
        guard let window else {
            isPaused = true
            return
        }
        let visible = window.occlusionState.contains(.visible)
        isPaused = !visible
        onOcclusionChange?(visible)
        occlusionObserver = NotificationCenter.default.addObserver(
            forName: NSWindow.didChangeOcclusionStateNotification,
            object: window,
            queue: .main
        ) { [weak self, weak window] _ in
            guard let self else { return }
            let state = window?.occlusionState.contains(.visible) ?? false
            self.isPaused = !state
            self.onOcclusionChange?(state)
        }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: bounds,
                                  options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
                                  owner: self,
                                  userInfo: nil)
        addTrackingArea(area)
        tracking = area
    }

    override func mouseMoved(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        onPointer?(CGPoint(x: point.x, y: bounds.height - point.y))
    }

    override func mouseEntered(with event: NSEvent) {
        mouseMoved(with: event)
    }

    override func mouseExited(with event: NSEvent) {
        onPointer?(CGPoint(x: -999, y: -999))
    }

    deinit {
        if let occlusionObserver {
            NotificationCenter.default.removeObserver(occlusionObserver)
        }
    }
}

private struct ShaderUniforms {
    var resTime: SIMD4<Float>
    var progPtr: SIMD4<Float>
}

final class ShaderRenderer: NSObject, MTKViewDelegate {
    static let device = MTLCreateSystemDefaultDevice()

    private let commandQueue: MTLCommandQueue?
    private let pipeline: MTLRenderPipelineState?
    private let sourceTexture: MTLTexture?
    private let paletteTexture: MTLTexture?
    private let sampler: MTLSamplerState?

    private var started = false
    private var startTime: CFTimeInterval = 0
    private var lastTime: CFTimeInterval = 0
    private var smoothedProgress: Float = 0
    private var velocity: Float = 0
    private var hasDrawn = false

    weak var view: MTKView?
    var mode: MetalMode = .dither
    var targetProgress: Float = 0
    var pointer: CGPoint = CGPoint(x: -999, y: -999)

    override init() {
        let device = ShaderRenderer.device
        commandQueue = device?.makeCommandQueue()

        if let device, let library = try? device.makeDefaultLibrary(bundle: .main) {
            let descriptor = MTLRenderPipelineDescriptor()
            descriptor.vertexFunction = library.makeFunction(name: "fullscreen_vertex")
            descriptor.fragmentFunction = library.makeFunction(name: "superflow_fragment")
            descriptor.colorAttachments[0].pixelFormat = .bgra8Unorm
            pipeline = try? device.makeRenderPipelineState(descriptor: descriptor)
        } else {
            pipeline = nil
        }

        if let device {
            let loader = MTKTextureLoader(device: device)
            if let url = Bundle.main.anyResource("DitherBase", "png") {
                sourceTexture = try? loader.newTexture(URL: url,
                                                       options: [.SRGB: false,
                                                                 .origin: MTKTextureLoader.Origin.topLeft])
            } else {
                sourceTexture = nil
            }
        } else {
            sourceTexture = nil
        }

        if let device {
            let descriptor = MTLSamplerDescriptor()
            descriptor.minFilter = .nearest
            descriptor.magFilter = .nearest
            descriptor.sAddressMode = .clampToEdge
            descriptor.tAddressMode = .clampToEdge
            sampler = device.makeSamplerState(descriptor: descriptor)
        } else {
            sampler = nil
        }

        paletteTexture = ShaderRenderer.makePalette(device: device)
        super.init()
    }

    func setMode(_ mode: MetalMode) {
        if self.mode != mode {
            self.mode = mode
        }
    }

    func mtkView(_ view: MTKView, drawableSizeWillChange size: CGSize) {}

    func draw(in view: MTKView) {
        guard let drawable = view.currentDrawable,
              let descriptor = view.currentRenderPassDescriptor,
              let commandQueue,
              let pipeline,
              let sourceTexture,
              let paletteTexture,
              let sampler,
              let commandBuffer = commandQueue.makeCommandBuffer(),
              let encoder = commandBuffer.makeRenderCommandEncoder(descriptor: descriptor) else {
            return
        }

        let now = CACurrentMediaTime()
        if !started {
            started = true
            startTime = now
            lastTime = now
        }
        let dt = min(0.1, max(0, now - lastTime))
        lastTime = now

        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        let target = min(1, max(0, targetProgress))
        if mode == .progress {
            if reduceMotion {
                smoothedProgress = target
                velocity = 0
            } else {
                // Critically damped spring: damping equals 2 * sqrt(stiffness),
                // so progress settles without overshoot.
                let stiffness: Float = 160
                let damping: Float = 2 * sqrt(stiffness)
                let step = Float(dt)
                let acceleration = stiffness * (target - smoothedProgress) - damping * velocity
                velocity += acceleration * step
                smoothedProgress = min(1, max(0, smoothedProgress + velocity * step))
            }
        }

        let time: Double = (mode == .dither && !reduceMotion) ? (now - startTime) : 0
        var uniforms = ShaderUniforms(
            resTime: SIMD4<Float>(Float(view.bounds.width), Float(view.bounds.height), Float(time), Float(mode.rawValue)),
            progPtr: SIMD4<Float>(mode == .progress ? smoothedProgress : 0,
                                  Float(pointer.x),
                                  reduceMotion ? -999 : Float(pointer.y),
                                  reduceMotion ? 1 : 0)
        )

        encoder.setRenderPipelineState(pipeline)
        encoder.setVertexBytes(&uniforms, length: MemoryLayout<ShaderUniforms>.stride, index: 0)
        encoder.setFragmentBytes(&uniforms, length: MemoryLayout<ShaderUniforms>.stride, index: 0)
        encoder.setFragmentTexture(sourceTexture, index: 0)
        encoder.setFragmentTexture(paletteTexture, index: 1)
        encoder.setFragmentSamplerState(sampler, index: 0)
        encoder.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4)
        encoder.endEncoding()

        commandBuffer.present(drawable)
        commandBuffer.commit()
        hasDrawn = true
    }

    private static func makePalette(device: MTLDevice?) -> MTLTexture? {
        guard let device else { return nil }
        var bytes = [UInt8]()
        bytes.reserveCapacity(40)
        for index in 0..<10 {
            let t = Double(index) / 9.0
            let lightness = 0.012 + t * 0.78
            let saturation = min(1, max(0.12, 0.7689 * (0.72 + t * 0.32) + 0.06))
            let rgb = hslToRGB(hue: 222.59, saturation: saturation, lightness: lightness)
            bytes.append(rgb.0)
            bytes.append(rgb.1)
            bytes.append(rgb.2)
            bytes.append(255)
        }
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm,
                                                                  width: 10,
                                                                  height: 1,
                                                                  mipmapped: false)
        descriptor.usage = .shaderRead
        descriptor.storageMode = .managed
        guard let texture = device.makeTexture(descriptor: descriptor) else { return nil }
        texture.replace(region: MTLRegionMake2D(0, 0, 10, 1),
                        mipmapLevel: 0,
                        withBytes: bytes,
                        bytesPerRow: 40)
        return texture
    }

    private static func hslToRGB(hue: Double, saturation: Double, lightness: Double) -> (UInt8, UInt8, UInt8) {
        let c = (1 - abs(2 * lightness - 1)) * saturation
        let x = c * (1 - abs((hue / 60).truncatingRemainder(dividingBy: 2) - 1))
        let m = lightness - c / 2
        let base: (Double, Double, Double)
        switch hue {
        case ..<60: base = (c, x, 0)
        case ..<120: base = (x, c, 0)
        case ..<180: base = (0, c, x)
        case ..<240: base = (0, x, c)
        case ..<300: base = (x, 0, c)
        default: base = (c, 0, x)
        }
        func channel(_ value: Double) -> UInt8 {
            UInt8(max(0, min(255, (value + m) * 255)).rounded())
        }
        return (channel(base.0), channel(base.1), channel(base.2))
    }
}
