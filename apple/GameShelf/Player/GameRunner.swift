import AVFoundation
import GameShelfCore
import QuartzCore

#if os(iOS)
  import UIKit
#else
  import AppKit
#endif

/// Drives an `EmulatorSession`: frames on a display link, emulation on its
/// own queue (the Rust core runs each game on its own thread), video into a
/// layer, audio through AVAudioEngine.
@MainActor
final class GameRunner: ObservableObject {
  let game: Game
  let emulator: EmulatorChoice
  let session: EmulatorSession
  let av: AvInfo
  let savePath: String
  let statePath: String

  @Published var paused = false
  @Published private(set) var error: String?
  /// Buttons held on the touch screen, merged with the controller's.
  var touchButtons: PadButtons = []
  weak var view: GameScreenView?

  private var displayLink: CADisplayLink?
  private let queue = DispatchQueue(label: "gameshelf.emulation", qos: .userInteractive)
  private var busy = false
  private var lastTick: CFTimeInterval = 0
  private var owed: Double = 0
  private let audio: AudioOutput
  private let started = Date()

  init(game: Game, emulator: EmulatorChoice, romPath: String) throws {
    self.game = game
    self.emulator = emulator
    let library = Library.shared.store
    savePath = library?.savePath(game: game, emulator: emulator.tag) ?? ""
    statePath = library?.statePath(game: game, emulator: emulator.tag) ?? ""
    let kind = emulator.emulatorKind(systemDir: library?.systemDir() ?? "")
    session = try EmulatorSession.open(kind: kind, romPath: romPath, savePath: savePath)
    av = try session.avInfo()
    audio = AudioOutput(sampleRate: av.sampleRate)
  }

  var playedSeconds: UInt64 { UInt64(Date().timeIntervalSince(started)) }

  func start() {
    audio.start()
    Controllers.shared.inGame = true
    #if os(iOS)
      let link = CADisplayLink(target: DisplayLinkTarget(self), selector: #selector(DisplayLinkTarget.tick(_:)))
      link.preferredFramesPerSecond = 60
    #else
      guard let link = (NSScreen.main ?? NSScreen.screens.first)?
        .displayLink(target: DisplayLinkTarget(self), selector: #selector(DisplayLinkTarget.tick(_:)))
      else { return }
    #endif
    link.add(to: .main, forMode: .common)
    displayLink = link
  }

  func stop() {
    displayLink?.invalidate()
    displayLink = nil
    audio.stop()
    Controllers.shared.inGame = false
    let session = session
    queue.sync { session.close() }  // writes the battery save
  }

  func setPaused(_ value: Bool) {
    paused = value
    Controllers.shared.inGame = !value
    if value { audio.pause() } else { audio.start() }
    lastTick = 0
  }

  /// Saves the battery file now (app goes to the background).
  func flush() {
    let session = session
    queue.async { try? session.flushSave() }
  }

  func saveState() async throws {
    let session = session, path = statePath
    try await onQueue { try session.saveState(path: path) }
  }

  func loadState() async throws {
    let session = session, path = statePath
    try await onQueue { try session.loadState(path: path) }
  }

  var hasState: Bool { FileManager.default.fileExists(atPath: statePath) }

  func reset() {
    let session = session
    queue.async { try? session.reset() }
  }

  private func onQueue(_ work: @escaping () throws -> Void) async throws {
    try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
      queue.async { continuation.resume(with: Result { try work() }) }
    }
  }

  fileprivate func tick(_ link: CADisplayLink) {
    guard !paused else { return }
    let now = link.timestamp
    if lastTick == 0 { lastTick = now - 1 / av.fps }
    owed += (now - lastTick) * av.fps
    lastTick = now
    // Never catch up more than a few frames after a hiccup.
    owed = min(owed, 3)
    guard owed >= 1, !busy else { return }
    let frames = Int(owed)
    owed -= Double(frames)
    busy = true
    let buttons = Controllers.shared.buttons().union(touchButtons).union(KeyboardInput.buttons()).rawValue
    let session = session
    let audio = audio
    queue.async { [weak self] in
      var last: VideoFrame?
      var failure: Error?
      for _ in 0..<frames {
        do {
          let frame = try session.runFrame(buttons: buttons)
          audio.push(frame.audio)
          last = frame
        } catch {
          failure = error
          break
        }
      }
      let image = last.flatMap(GameRunner.image)
      DispatchQueue.main.async {
        guard let self else { return }
        self.busy = false
        if let image { self.view?.show(image) }
        if let failure {
          self.error = describe(failure)
          self.setPaused(true)
        }
      }
    }
  }

  nonisolated private static func image(from frame: VideoFrame) -> CGImage? {
    let width = Int(frame.width), height = Int(frame.height)
    guard width > 0, height > 0, frame.rgba.count >= width * height * 4,
      let provider = CGDataProvider(data: frame.rgba as CFData)
    else { return nil }
    return CGImage(
      width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
      space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
      provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent)
  }
}

/// CADisplayLink retains its target: this breaks the cycle with the runner.
private final class DisplayLinkTarget {
  weak var runner: GameRunner?
  init(_ runner: GameRunner) { self.runner = runner }
  @objc func tick(_ link: CADisplayLink) {
    MainActor.assumeIsolated { runner?.tick(link) }
  }
}

/// Stereo float audio from the emulator into AVAudioEngine, through a ring buffer.
final class AudioOutput: @unchecked Sendable {
  private let engine = AVAudioEngine()
  private let lock = NSLock()
  private var ring: [Float]
  private var readIndex = 0
  private var count = 0
  private let capacity: Int
  private let sampleRate: Double
  private var source: AVAudioSourceNode?

  init(sampleRate: Double) {
    self.sampleRate = sampleRate
    // A quarter second of stereo audio; more than that is latency and gets dropped.
    capacity = Int(sampleRate / 4) * 2
    ring = [Float](repeating: 0, count: capacity)
    guard let format = AVAudioFormat(standardFormatWithSampleRate: sampleRate, channels: 2) else { return }
    let source = AVAudioSourceNode(format: format) { [unowned self] _, _, frameCount, bufferList -> OSStatus in
      let buffers = UnsafeMutableAudioBufferListPointer(bufferList)
      guard buffers.count >= 2,
        let left = buffers[0].mData?.assumingMemoryBound(to: Float.self),
        let right = buffers[1].mData?.assumingMemoryBound(to: Float.self)
      else { return noErr }
      self.pull(left: left, right: right, frames: Int(frameCount))
      return noErr
    }
    self.source = source
    engine.attach(source)
    engine.connect(source, to: engine.mainMixerNode, format: format)
  }

  func start() {
    #if os(iOS)
      try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .default, options: [])
      try? AVAudioSession.sharedInstance().setActive(true)
    #endif
    if !engine.isRunning { try? engine.start() }
  }

  func pause() { engine.pause() }

  func stop() {
    engine.stop()
    #if os(iOS)
      try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    #endif
  }

  /// Interleaved stereo samples from one emulated frame.
  func push(_ samples: [Float]) {
    lock.lock()
    defer { lock.unlock() }
    var i = 0
    while i + 1 < samples.count {
      if count + 2 > capacity {  // full: drop the oldest stereo frame
        readIndex = (readIndex + 2) % capacity
        count -= 2
      }
      ring[(readIndex + count) % capacity] = samples[i]
      ring[(readIndex + count + 1) % capacity] = samples[i + 1]
      count += 2
      i += 2
    }
  }

  private func pull(left: UnsafeMutablePointer<Float>, right: UnsafeMutablePointer<Float>, frames: Int) {
    lock.lock()
    defer { lock.unlock() }
    for i in 0..<frames {
      if count >= 2 {
        left[i] = ring[readIndex]
        right[i] = ring[(readIndex + 1) % capacity]
        readIndex = (readIndex + 2) % capacity
        count -= 2
      } else {
        left[i] = 0
        right[i] = 0
      }
    }
  }
}
