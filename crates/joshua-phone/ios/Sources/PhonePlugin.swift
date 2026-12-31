// What Rust can ask of the iPhone. Each method answers one command of
// `app/src-tauri/src/native.rs`; the work is in the other files.
//
// Tauri calls them one after the other on a single queue that every plugin
// shares, so nothing here may wait: slow work moves to a queue of its own and
// answers from there.
import Foundation
import Tauri
import UIKit
import WebKit
import os

final class PhonePlugin: Plugin {
  private let sound = SoundSession()
  private let player = NowPlaying()
  private let folders = Folders()
  private let camera = Camera()
  private weak var webview: WKWebView?
  /// The system's sound calls block, some for a good part of a second.
  private let soundQueue = DispatchQueue(label: "joshua.sound", qos: .userInitiated)

  override func load(webview: WKWebView) {
    self.webview = webview
    // The interface keeps clear of the status bar by itself. With iOS doing it
    // as well, an iPad showed a white strip at the bottom, as high as that bar.
    webview.scrollView.contentInsetAdjustmentBehavior = .never
    webview.setBackground(.interface)
  }

  // MARK: Events

  private struct ListenArgs: Decodable { let events: Channel }

  /// The first call: gets everything ready, and from now on sends what
  /// happens outside the app to Rust (see `Event`). Not done in `init`, which
  /// runs before the system has started the app.
  @objc func listen(_ invoke: Invoke) throws {
    let events = try invoke.parseArgs(ListenArgs.self).events
    let send: (Event) -> Void = { events.send($0.message) }
    DispatchQueue.main.async { [self] in
      Backup.keepRemakeableFilesOut()
      sound.start(isPlaying: { [player] in player.isPlaying }, send)
      player.start(send)
      camera.onStopped = { send(.cameraStopped) }
      sound.note = { send(.note($0)) }
      Visibility.start(send) { [weak self, sound, soundQueue] in
        self?.stopDrawing()
        soundQueue.async { try? sound.settle() }
      }
      invoke.resolve()
    }
  }

  // MARK: Playing

  private struct NowPlayingArgs: Decodable { let song: NowPlaying.Song? }

  @objc func setNowPlaying(_ invoke: Invoke) throws {
    let song = try invoke.parseArgs(NowPlayingArgs.self).song
    DispatchQueue.main.async { [player] in player.show(song) }
    invoke.resolve()
  }

  private struct SwitchArgs: Decodable { let on: Bool }

  /// Whether the "next" button has somewhere to go.
  @objc func setHasNext(_ invoke: Invoke) throws {
    let on = try invoke.parseArgs(SwitchArgs.self).on
    DispatchQueue.main.async { [player] in player.hasNext = on }
    invoke.resolve()
  }

  /// The sound output opens or has closed.
  @objc func setOutput(_ invoke: Invoke) throws {
    let on = try invoke.parseArgs(SwitchArgs.self).on
    answer(invoke, on: soundQueue) { [sound] in try sound.setOutput(on) }
  }

  private struct RecordingArgs: Decodable {
    let on: Bool
    let input: String?
  }

  @objc func setRecordingSession(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(RecordingArgs.self)
    soundQueue.async { [sound] in
      invoke.finish(Result { try sound.setRecording(args.on, from: args.input) })
    }
  }

  /// How long the sound devices take: recordings are lined up with it.
  @objc func soundDelay(_ invoke: Invoke) {
    soundQueue.async { [sound] in invoke.resolve(sound.delay()) }
  }

  @objc func audioInputs(_ invoke: Invoke) {
    soundQueue.async { [sound] in invoke.resolve(sound.inputs()) }
  }

  @objc func requestMicrophone(_ invoke: Invoke) {
    Microphone.request { allowed in invoke.resolve(["value": allowed]) }
  }

  // MARK: Filming

  private struct CameraArgs: Decodable { let front: Bool }

  @objc func openCamera(_ invoke: Invoke) throws {
    let front = try invoke.parseArgs(CameraArgs.self).front
    camera.open(front: front, behind: webview) { invoke.finish($0) }
  }

  @objc func closeCamera(_ invoke: Invoke) {
    camera.close(webview) { invoke.resolve() }
  }

  @objc func startFilming(_ invoke: Invoke) throws {
    let file = URL(fileURLWithPath: try invoke.parseArgs(PathArgs.self).path)
    camera.film(to: file) { invoke.finish($0.map { ["value": $0] }) }
  }

  @objc func stopFilming(_ invoke: Invoke) {
    camera.stopFilm { invoke.finish($0) }
  }

  /// The clock of the pictures. Rust asks for it to compare it with its own.
  @objc func hostTime(_ invoke: Invoke) {
    invoke.resolve(["value": Camera.hostTime()])
  }

  // MARK: Videos to share

  private let videoLock = NSLock()
  /// Ends the video that is being made, and whether its pictures are drawn.
  private var making: (stop: Stop, drawn: Bool)?

  private struct FilmArgs: Decodable { let film: String }

  @objc func filmShape(_ invoke: Invoke) throws {
    let film = URL(fileURLWithPath: try invoke.parseArgs(FilmArgs.self).film)
    answer(invoke) { try await Video.shape(of: film) }
  }

  private struct RangeArgs: Decodable {
    let film: String
    let at: Double
    let copied: Bool
  }

  @objc func filmRange(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(RangeArgs.self)
    answer(invoke) { try await Video.range(of: URL(fileURLWithPath: args.film), at: args.at, copied: args.copied) }
  }

  private struct StillArgs: Decodable {
    let film: String
    let at: Double
    let look: Look?
    let side: Double
  }

  @objc func filmStill(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(StillArgs.self)
    answer(invoke) {
      let film = URL(fileURLWithPath: args.film)
      let jpeg = try await Painter.still(of: film, at: args.at, look: args.look, side: args.side)
      return ["value": jpeg.base64EncodedString()]
    }
  }

  private struct MakeArgs: Decodable {
    let parts: Video.Parts
    let to: String
    let progress: Channel
  }

  @objc func makeVideo(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(MakeArgs.self)
    let stop = Stop()
    videoLock.withLock { making = (stop, args.parts.look != nil) }
    answer(invoke) {
      try await Video.make(args.parts, URL(fileURLWithPath: args.to), stop) { try? args.progress.send(["value": $0]) }
      return Nothing()
    }
  }

  private struct SoundArgs: Decodable {
    let sound: String
    let to: String
    let progress: Channel
  }

  @objc func encodeSound(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(SoundArgs.self)
    answer(invoke) {
      let (sound, file) = (URL(fileURLWithPath: args.sound), URL(fileURLWithPath: args.to))
      try await Sound.encode(sound, file) { try? args.progress.send(["value": $0]) }
      return Nothing()
    }
  }

  @objc func cancelVideo(_ invoke: Invoke) {
    videoLock.withLock { making?.stop.now(PhoneError(code: "cancelled", text: "cancelled")) }
    invoke.resolve()
  }

  /// iOS takes the graphics chip and the encoder from an app that nobody
  /// sees. Ends what needs them; Rust begins again when the app is back.
  private func stopDrawing() {
    videoLock.withLock { if let making, making.drawn { making.stop.now(PhoneError.interrupted) } }
  }

  @objc func playVideo(_ invoke: Invoke) throws {
    let file = URL(fileURLWithPath: try invoke.parseArgs(PathArgs.self).path)
    DispatchQueue.main.async { [self] in
      invoke.finish(Result { try Watch.present(file, over: topViewController) }.map { Nothing() })
    }
  }

  // MARK: Finishing in the background

  private var backgroundTasks: [Int: UIBackgroundTaskIdentifier] = [:]
  private struct TaskArgs: Decodable { let id: Int }

  /// Asks for time to finish something short, such as opening the next song
  /// after a button on the lock screen woke the app.
  @objc func beginTask(_ invoke: Invoke) throws {
    let id = try invoke.parseArgs(TaskArgs.self).id
    DispatchQueue.main.async { [self] in
      backgroundTasks[id] = UIApplication.shared.beginBackgroundTask(withName: "Joshua+") { [weak self] in
        self?.endTask(id)
      }
      invoke.resolve()
    }
  }

  @objc func endTask(_ invoke: Invoke) throws {
    let id = try invoke.parseArgs(TaskArgs.self).id
    DispatchQueue.main.async { [self] in endTask(id) }
    invoke.resolve()
  }

  private func endTask(_ id: Int) {
    guard let task = backgroundTasks.removeValue(forKey: id) else { return }
    UIApplication.shared.endBackgroundTask(task)
  }

  /// What the app may still take before iOS closes it. The system answers 0
  /// where it sets no limit, as in the simulator.
  @objc func freeMemory(_ invoke: Invoke) {
    let left = os_proc_available_memory()
    invoke.resolve(["value": left > 0 ? left : Int(ProcessInfo.processInfo.physicalMemory)])
  }

  // MARK: Files

  private struct PathArgs: Decodable { let path: String }

  @objc func shareFile(_ invoke: Invoke) throws {
    let file = URL(fileURLWithPath: try invoke.parseArgs(PathArgs.self).path)
    DispatchQueue.main.async { [self] in
      ShareSheet.present(file, over: topViewController) { invoke.finish($0) }
    }
  }

  @objc func pickFolder(_ invoke: Invoke) {
    DispatchQueue.main.async { [self] in
      folders.pick(over: topViewController) { invoke.finish($0) }
    }
  }

  @objc func renewFolder(_ invoke: Invoke) throws {
    folders.renew(try invoke.parseArgs(Folders.FolderArgs.self)) { invoke.finish($0) }
  }

  @objc func listFolder(_ invoke: Invoke) throws {
    folders.list(try invoke.parseArgs(Folders.ListArgs.self)) { invoke.finish($0) }
  }

  @objc func copyFromFolder(_ invoke: Invoke) throws {
    folders.copy(try invoke.parseArgs(Folders.CopyArgs.self)) { invoke.finish($0) }
  }

  // MARK: Helpers

  private func answer(_ invoke: Invoke, on queue: DispatchQueue, _ work: @escaping () throws -> Void) {
    queue.async {
      invoke.finish(
        Result {
          try work()
          return Nothing()
        })
    }
  }

  private func answer<T: Encodable>(_ invoke: Invoke, _ work: @escaping () async throws -> T) {
    Task {
      do { invoke.finish(.success(try await work())) } catch { invoke.finish(Result<T, Error>.failure(error)) }
    }
  }

  /// The screen a sheet can be presented from.
  private var topViewController: UIViewController? {
    var top = manager.viewController
    while let next = top?.presentedViewController, !next.isBeingDismissed { top = next }
    return top
  }
}

/// A command that has nothing to say but that it is done.
struct Nothing: Encodable {
  func encode(to encoder: Encoder) throws {
    var value = encoder.singleValueContainer()
    try value.encodeNil()
  }
}

/// An error Rust knows by its code. The text is for the log and never holds
/// a path or a name.
struct PhoneError: Error {
  let code: String
  let text: String
}

extension Invoke {
  func finish<T: Encodable>(_ result: Result<T, Error>) {
    switch result {
    case .success(let value): resolve(value)
    case .failure(let error as PhoneError): reject(error.text, code: error.code)
    case .failure(let error as NSError): reject("\(error.domain) \(error.code)", code: "io")
    }
  }
}

/// `public`, or an optimised build hides the name and Rust cannot link to it.
@_cdecl("init_plugin_joshua_phone")
public func initPlugin() -> Plugin {
  PhonePlugin()
}
