// How the app's sound lives with the rest of the iPhone: calls, Siri,
// headphones, the Silent switch and other apps that play.
import AVFAudio
import UIKit

/// Everything but `start` and the notifications runs on one queue.
final class SoundSession {
  private let session = AVAudioSession.sharedInstance()
  private var recording = false
  private var outputOpen = false
  /// An interruption stopped a song that was playing.
  private var resumeAfterwards = false
  /// More than this only makes files and work larger. A USB interface can be
  /// left at 192 kHz by another device whose rate it does not have.
  private static let highestRate = 48_000.0

  /// Playing along is the point of the app, so it is heard with the Silent
  /// switch on. This does not start the session: opening Joshua+ does not
  /// stop the music of another app, the first sound does.
  private func configure() throws {
    if recording {
      // `measurement` keeps the system's processing (gain control, filters)
      // away from the microphone: a take is saved as it arrived. The price is
      // that the built-in speaker plays more quietly meanwhile. The microphone
      // of Bluetooth headphones is left out (it would turn them into a
      // telephone), but they can still play.
      try session.setCategory(
        .playAndRecord, mode: .measurement, options: [.defaultToSpeaker, .allowBluetoothA2DP])
    } else {
      try session.setCategory(.playback, mode: .default)
    }
    // A call that only rings does not cut a take in half.
    try? session.setPrefersNoInterruptionsFromSystemAlerts(recording)
    limitRate()
  }

  private func limitRate() {
    if session.sampleRate > Self.highestRate { try? session.setPreferredSampleRate(44_100) }
  }

  func setOutput(_ open: Bool) throws {
    if open { try session.setActive(true) }
    outputOpen = open
    try settle()
  }

  struct Input: Encodable {
    let id: String
    let name: String
    let active: Bool
  }

  /// How long the devices themselves take, in seconds, and which they are.
  struct Delay: Encodable {
    let input: Double
    let output: Double
    let block: Double
    let from: String
    let to: String
    /// The sound leaves through a USB interface.
    let usb: Bool
  }

  func delay() -> Delay {
    let route = session.currentRoute
    return Delay(
      input: session.inputLatency, output: session.outputLatency, block: session.ioBufferDuration,
      from: route.inputs.first?.portName ?? "", to: route.outputs.first?.portName ?? "",
      usb: route.outputs.first?.portType == .usbAudio)
  }

  /// What can be recorded from: iOS lists it only in a recording session.
  func inputs() -> [Input] {
    let current = session.currentRoute.inputs.first
    // The one in use is always shown, even if iOS does not list it.
    let others = (session.availableInputs ?? []).filter { $0.uid != current?.uid }
    return ([current].compactMap { $0 } + others).map {
      Input(id: $0.uid, name: $0.portName, active: $0.uid == current?.uid)
    }
  }

  /// How the change to another input went.
  struct Change: Encodable {
    /// The input that was asked for, if iOS stayed with another one.
    var refused: String?
    /// iOS has a list of its own to choose the input from.
    var canPick = false
    /// What was tried, for the log.
    var steps: [String] = []
  }

  /// What is recorded from if the user chose nothing, or something that is
  /// not connected: the interface that is also heard. A webcam on the same
  /// hub is a USB microphone too, and iOS would take whatever was connected
  /// last. Without an interface iOS decides.
  private func interface(of inputs: [AVAudioSessionPortDescription]) -> AVAudioSessionPortDescription? {
    guard let heard = session.currentRoute.outputs.first, heard.portType == .usbAudio else { return nil }
    return inputs.first { $0.portType == .usbAudio && ($0.uid == heard.uid || $0.portName == heard.portName) }
  }

  /// Waits until `wanted` is the input, or any if it is `nil`.
  private func arrives(_ wanted: String?, within seconds: Double) -> Bool {
    let limit = Date(timeIntervalSinceNow: seconds)
    while true {
      if let current = session.currentRoute.inputs.first, wanted == nil || current.uid == wanted { return true }
      if Date() >= limit { return false }
      Thread.sleep(forTimeInterval: 0.02)
    }
  }

  /// Asks iOS for an input, more firmly each time: with two USB devices it
  /// tends to stay with the one that was connected last.
  private func choose(_ input: String?) -> Change {
    var change = Change()
    let inputs = session.availableInputs ?? []
    let wanted = inputs.first { $0.uid == input } ?? interface(of: inputs)
    change.steps.append("\(inputs.map(\.portName)), now \(session.currentRoute.inputs.first?.portName ?? "none")")
    let ask = { [session] (how: String) in
      let port = session.availableInputs?.first { $0.uid == wanted?.uid }
      do {
        try session.setPreferredInput(port)
        change.steps.append("\(how): asked for \(port?.portName ?? "any")")
      } catch {
        change.steps.append("\(how): error \((error as NSError).code)")
      }
    }
    ask("running")
    var there = arrives(wanted?.uid, within: 1)
    if !there, wanted != nil {
      try? session.setActive(false)
      try? session.setActive(true)
      ask("started again")
      there = arrives(wanted?.uid, within: 1)
    }
    if !there, wanted != nil {
      // Without an output the input is all iOS has to decide on.
      try? session.setCategory(.record, mode: .measurement)
      ask("input only")
      there = arrives(wanted?.uid, within: 1)
      try? configure()
      there = arrives(wanted?.uid, within: there ? 0.5 : 0)
    }
    if !there { change.refused = wanted?.portName }
    change.steps.append("then \(session.currentRoute.inputs.first?.portName ?? "none")")
    // An interface has more channels than the two iOS gives an app by itself.
    try? session.setPreferredInputNumberOfChannels(session.maximumInputNumberOfChannels)
    return change
  }

  /// Comes back once the microphone is really there: an input opened before
  /// that would deliver nothing. `input` is what the user chose.
  func setRecording(_ on: Bool, from input: String?) throws -> Change {
    recording = on
    var change = Change()
    do {
      try configure()
      if on {
        try session.setActive(true)
        change = choose(input)
        limitRate()
        if #available(iOS 26, *) { change.canPick = true }
        change.steps.append("\(Int(session.sampleRate)) Hz")
      }
    } catch {
      recording = false
      try? configure()
      throw error
    }
    try settle()
    return change
  }

  /// Lets go of the sound when nothing uses it and nobody looks at the app.
  /// Apple asks for it, and without it a paused app would stay awake. While
  /// the app is visible it keeps the session, so that the volume buttons
  /// still turn the music and not the ringer.
  func settle() throws {
    guard !outputOpen, !recording else { return }
    let hidden = DispatchQueue.main.sync { UIApplication.shared.applicationState == .background }
    if hidden { try session.setActive(false) }
  }

  // MARK: What happens around the app

  /// `isPlaying`: whether the lock screen shows a song that plays.
  func start(isPlaying: @escaping () -> Bool, _ send: @escaping (Event) -> Void) {
    try? configure()
    observeInterruptions(isPlaying, send)
    let center = NotificationCenter.default
    // Unplugged headphones must not play to the whole room.
    center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { note in
      let reason = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
      if reason == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue { send(.pause) }
    }
    // The system's sound was restarted: set it up again, and let the user
    // start the music, as Apple asks. The output notices by itself that its
    // stream is gone.
    center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: .main) {
      [weak self] _ in
      try? self?.configure()
      send(.pause)
    }
  }

  private func observeInterruptions(_ isPlaying: @escaping () -> Bool, _ send: @escaping (Event) -> Void) {
    let center = NotificationCenter.default
    let began = { [weak self] in
      guard let self else { return }
      resumeAfterwards = isPlaying()
      send(.pause)
    }
    let ended = { [weak self] (shouldResume: Bool) in
      guard let self else { return }
      if shouldResume, resumeAfterwards, !isPlaying() { send(.play) }
      resumeAfterwards = false
    }
    if #available(iOS 27, *) {
      center.addObserver(forName: AVAudioSession.didBecomeInactiveNotification, object: nil, queue: .main) { note in
        let context = note.userInfo?[AVAudioSession.deactivationContextKey] as? AVAudioSession.DeactivationContext
        if context?.source == .system { began() }
      }
      center.addObserver(forName: AVAudioSession.resumptionRecommendationNotification, object: nil, queue: .main) {
        note in
        let context = note.userInfo?[AVAudioSession.resumptionContextKey] as? AVAudioSession.ResumptionContext
        ended(context?.recommendation == .shouldResume)
      }
    } else {
      center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { note in
        guard let type = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt else { return }
        if type == AVAudioSession.InterruptionType.began.rawValue { return began() }
        let options = note.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
        ended(AVAudioSession.InterruptionOptions(rawValue: options).contains(.shouldResume))
      }
    }
  }
}

enum Microphone {
  /// Asks the user the first time; afterwards the system remembers.
  static func request(_ answer: @escaping (Bool) -> Void) {
    if #available(iOS 17, *) {
      AVAudioApplication.requestRecordPermission(completionHandler: answer)
    } else {
      AVAudioSession.sharedInstance().requestRecordPermission(answer)
    }
  }
}
