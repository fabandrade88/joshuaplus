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
  /// The interface that plays the song, noted before a recording changes
  /// the devices.
  private var interface: String?
  /// The rate of most songs. An interface is asked for it, because a webcam
  /// on the same hub can leave it at 192 kHz.
  private static let songRate = 44_100.0
  /// Writes into the log what is about to be done: if iOS never comes back
  /// from it, the last line says from what.
  var note: (String) -> Void = { _ in }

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
    try? session.setPreferredSampleRate(interface == nil ? 0 : Self.songRate)
  }

  private func noteInterface() {
    guard !recording, let heard = session.currentRoute.outputs.first else { return }
    interface = isWired(heard) ? heard.portName : nil
  }

  /// Whether it is connected to the phone's socket. The type does not say what
  /// it is: a Scarlett 2i2 on a hub is "Headphones" to iOS, with a "wired
  /// microphone" of the same name, while a webcam next to it is USB audio.
  private func isWired(_ output: AVAudioSessionPortDescription) -> Bool {
    let others: [AVAudioSession.Port] = [
      .builtInSpeaker, .builtInReceiver, .bluetoothA2DP, .bluetoothHFP, .bluetoothLE, .airPlay, .carAudio,
    ]
    return !others.contains(output.portType)
  }

  private var route: String {
    let now = session.currentRoute
    let names = { (ports: [AVAudioSessionPortDescription]) in ports.map { "\($0.portName) [\($0.portType.rawValue)]" }.joined(separator: " + ") }
    return "\(names(now.inputs)) -> \(names(now.outputs)), \(Int(session.sampleRate)) Hz"
  }

  func setOutput(_ open: Bool) throws {
    if open {
      noteInterface()
      try session.setActive(true)
    }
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
    /// The sound leaves through the phone's socket.
    let wired: Bool
  }

  func delay() -> Delay {
    let route = session.currentRoute
    return Delay(
      input: session.inputLatency, output: session.outputLatency, block: session.ioBufferDuration,
      from: route.inputs.first?.portName ?? "", to: route.outputs.first?.portName ?? "",
      wired: route.outputs.first.map(isWired) ?? false)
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
  }

  /// Comes back once the microphone is really there: an input opened before
  /// that would deliver nothing. `input` is what the user chose. Without a
  /// choice, or while it is not connected, the interface that plays the song
  /// is recorded, and without an interface iOS decides. (By itself it takes
  /// the USB microphone that was connected last, be it a webcam.)
  func setRecording(_ on: Bool, from input: String?) throws -> Change {
    noteInterface()
    let wasRecording = recording
    recording = on
    var change = Change()
    do {
      if on {
        change = try start(input)
      } else {
        try configure()
        if wasRecording { note("recording ended: \(route)") }
      }
    } catch {
      note("failed: \((error as NSError).code)")
      recording = false
      try? configure()
      throw error
    }
    try settle()
    return change
  }

  /// Chooses the input while nothing runs, so that iOS starts with it.
  private func start(_ input: String?) throws -> Change {
    var change = Change()
    note("was \(route); stopping")
    try? session.setActive(false)
    note("preparing")
    try configure()
    var wanted = port(input)
    note("asking for \(wanted?.portName ?? "any")")
    try? session.setPreferredInput(wanted)
    note("starting")
    try session.setActive(true)
    if wanted == nil, input != nil || interface != nil {
      // Some inputs are listed only now.
      wanted = port(input)
      note("asking again for \(wanted?.portName ?? "any")")
      if wanted != nil { try? session.setPreferredInput(wanted) }
    }
    if !arrives(wanted?.uid, within: 1.5) {
      note("still \(route)")
      change.refused = wanted?.portName
    }
    // An interface has more channels than the two iOS gives an app by itself.
    try? session.setPreferredInputNumberOfChannels(session.maximumInputNumberOfChannels)
    note("now \(route)")
    return change
  }

  /// The input the user chose, or the one of the interface that is heard.
  private func port(_ input: String?) -> AVAudioSessionPortDescription? {
    let inputs = session.availableInputs ?? []
    return inputs.first { $0.uid == input } ?? inputs.first { $0.portName == interface }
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
      if AVAudioApplication.shared.recordPermission == .granted { return answer(true) }
      AVAudioApplication.requestRecordPermission(completionHandler: answer)
    } else {
      AVAudioSession.sharedInstance().requestRecordPermission(answer)
    }
  }
}
