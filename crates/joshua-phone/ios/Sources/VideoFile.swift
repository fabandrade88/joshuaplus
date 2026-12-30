// The two things done with a video file: writing what the camera sees, and
// making a video of it with the sound afterwards. Nothing here knows the
// camera or the screen.
import AVFoundation

/// A film being written, without sound. It can be read up to its last second
/// at any moment, also after the app was closed.
final class Film {
  /// When its first picture was taken, on the clock of the camera.
  let start: CMTime
  private let url: URL
  private let writer: AVAssetWriter
  private let input: AVAssetWriterInput
  private var count = Count(pictures: 0, leftOut: 0)

  struct Count: Encodable {
    var pictures: Int
    /// The phone could not keep up with them.
    var leftOut: Int
  }

  /// `first` decides the size and is the first picture.
  init(_ url: URL, first: CMSampleBuffer) throws {
    guard let size = CMSampleBufferGetFormatDescription(first).map(CMVideoFormatDescriptionGetDimensions) else {
      throw PhoneError(code: "unavailable", text: "a picture without a format")
    }
    self.url = url
    start = CMSampleBufferGetPresentationTimeStamp(first)
    writer = try AVAssetWriter(outputURL: url, fileType: .mov)
    writer.movieFragmentInterval = CMTime(value: 1, timescale: 1)
    // What an iPhone uses for the same picture. The joined video can only
    // begin at a key frame: with one every half second, it begins just before
    // the song.
    input = AVAssetWriterInput(
      mediaType: .video,
      outputSettings: [
        AVVideoCodecKey: AVVideoCodecType.hevc,
        AVVideoWidthKey: Int(size.width),
        AVVideoHeightKey: Int(size.height),
        AVVideoCompressionPropertiesKey: [
          AVVideoAverageBitRateKey: 8_000_000,
          AVVideoExpectedSourceFrameRateKey: 30,
          AVVideoMaxKeyFrameIntervalDurationKey: 0.5,
          AVVideoAllowFrameReorderingKey: false,
        ] as [String: Any],
      ])
    input.expectsMediaDataInRealTime = true
    input.mediaTimeScale = 90_000
    writer.add(input)
    guard writer.startWriting() else { throw writer.error ?? PhoneError(code: "io", text: "the film did not start") }
    writer.startSession(atSourceTime: start)
    _ = add(first)
  }

  /// `false` once nothing more can be written, for example on a full disk. A
  /// picture that comes too fast is left out, and that is fine.
  func add(_ picture: CMSampleBuffer) -> Bool {
    if input.isReadyForMoreMediaData, input.append(picture) { count.pictures += 1 } else { count.leftOut += 1 }
    return writer.status == .writing
  }

  /// The camera itself left one out.
  func missed() { count.leftOut += 1 }

  /// What was written before an error counts too.
  func finish(_ done: @escaping (Result<Count, Error>) -> Void) {
    let check = { [self] in
      Task {
        let length = try? await AVURLAsset(url: url).load(.duration)
        let usable = (length?.seconds ?? 0) > 0
        done(usable ? .success(count) : .failure(writer.error ?? PhoneError(code: "io", text: "an empty film")))
      }
    }
    guard writer.status == .writing else { return _ = check() }
    input.markAsFinished()
    writer.finishWriting { _ = check() }
  }
}

enum Video {
  struct Shape: Encodable {
    let width: Int
    let height: Int
    let secs: Double
  }

  struct Range: Encodable {
    let from: Double
    let to: Double
  }

  private static func picture(of asset: AVURLAsset) async throws -> AVAssetTrack {
    guard let track = try await asset.loadTracks(withMediaType: .video).first else {
      throw PhoneError(code: "io", text: "a file without a picture")
    }
    return track
  }

  static func shape(of film: URL) async throws -> Shape {
    let (size, range) = try await picture(of: AVURLAsset(url: film)).load(.naturalSize, .timeRange)
    return Shape(width: Int(size.width), height: Int(size.height), secs: range.end.seconds)
  }

  /// Where a video of the film can begin so that it shows the moment `at`,
  /// and where the film ends. That is the last picture until then, or the
  /// last key frame if the pictures are to be `copied`.
  static func range(of film: URL, at: Double, copied: Bool) async throws -> Range {
    let track = try await picture(of: AVURLAsset(url: film))
    let whole = try await track.load(.timeRange)
    let wanted = CMTime(seconds: max(at, 0), preferredTimescale: 90_000)
    guard let cursor = track.makeSampleCursor(presentationTimeStamp: wanted) else {
      throw PhoneError(code: "io", text: "a film that cannot be searched")
    }
    while copied, !cursor.currentSampleSyncInfo.sampleIsFullSync.boolValue, cursor.stepInDecodeOrder(byCount: -1) == -1
    {}
    return Range(from: cursor.presentationTimeStamp.seconds, to: whole.end.seconds)
  }

  /// What a video is made of.
  struct Parts: Decodable {
    let film: String
    /// The part of the film, in seconds. It begins where `range` says.
    let from: Double
    let to: Double
    /// Starts with the first picture and is as long as the part.
    let sound: String
    /// How to draw the pictures; without it they are copied as they are.
    let look: Look?
  }

  /// Writes an MP4 file. After an error, or once `stop` was asked for, there
  /// is none. `progress` goes from 0 to 1.
  static func make(_ parts: Parts, _ url: URL, _ stop: Stop, _ progress: @escaping (Double) -> Void) async throws {
    do { try await write(parts, url, stop, progress) } catch {
      try? FileManager.default.removeItem(at: url)
      // The reason to stop comes first: what fails after it only follows.
      try stop.check()
      throw PhoneError.wasInterrupted(error) ? PhoneError.interrupted : error
    }
  }

  private static func write(_ parts: Parts, _ url: URL, _ stop: Stop, _ progress: @escaping (Double) -> Void)
    async throws
  {
    let filmAsset = AVURLAsset(url: URL(fileURLWithPath: parts.film))
    let soundAsset = AVURLAsset(url: URL(fileURLWithPath: parts.sound))
    let filmTrack = try await picture(of: filmAsset)
    guard let soundTrack = try await soundAsset.loadTracks(withMediaType: .audio).first,
      let format = try await filmTrack.load(.formatDescriptions).first
    else { throw PhoneError(code: "io", text: "a file without sound") }

    let start = CMTime(seconds: parts.from, preferredTimescale: 90_000)
    let end = CMTime(seconds: parts.to, preferredTimescale: 90_000)
    let filmReader = try AVAssetReader(asset: filmAsset)
    // A little earlier: rounding must not cost the key frame. What this
    // brings along is left out below, for good: an app that ignores hidden
    // pictures at the start would play the sound out of time.
    let margin = CMTime(value: 1, timescale: 100)
    filmReader.timeRange = CMTimeRange(start: CMTimeMaximum(start - margin, .zero), end: end)
    let painter = parts.look.map { Painter($0) }
    let decoded: [String: Any] = [
      kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
      kCVPixelBufferMetalCompatibilityKey as String: true,
    ]
    let pictures = AVAssetReaderTrackOutput(track: filmTrack, outputSettings: painter == nil ? nil : decoded)
    let soundReader = try AVAssetReader(asset: soundAsset)
    let samples = AVAssetReaderTrackOutput(track: soundTrack, outputSettings: [AVFormatIDKey: kAudioFormatLinearPCM])

    let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
    writer.shouldOptimizeForNetworkUse = true
    let video = AVAssetWriterInput(
      mediaType: .video, outputSettings: parts.look.map(encoded), sourceFormatHint: painter == nil ? format : nil)
    video.mediaTimeScale = 90_000
    let rate = try await soundTrack.load(.naturalTimeScale)
    let audio = AVAssetWriterInput(
      mediaType: .audio,
      outputSettings: [
        AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: Double(rate), AVNumberOfChannelsKey: 2,
        AVEncoderBitRateKey: 320_000,
      ])
    filmReader.add(pictures)
    soundReader.add(samples)
    writer.add(video)
    writer.add(audio)
    guard filmReader.startReading(), soundReader.startReading(), writer.startWriting() else {
      throw filmReader.error ?? soundReader.error ?? writer.error ?? PhoneError(code: "io", text: "nothing to join")
    }
    writer.startSession(atSourceTime: .zero)
    let copying = Copying(writer: writer, stop: stop)
    // Nor one that is over at once at the end.
    let tolerance = CMTime(value: 1, timescale: 200)
    let progress = Percent(tell: progress)
    async let videoDone: Void = copying.pass(pictures, to: video) { picture in
      let time = CMSampleBufferGetPresentationTimeStamp(picture)
      guard time > start - tolerance, time < end - tolerance else { return nil }
      progress.reached((time - start).seconds / (end - start).seconds)
      return moved(try painter?.paint(picture) ?? picture, start)
    }
    async let audioDone: Void = copying.pass(samples, to: audio) { $0 }
    do { _ = try await (videoDone, audioDone) } catch {
      writer.cancelWriting()
      throw error
    }
    if let error = filmReader.error ?? soundReader.error { throw error }
    await writer.finishWriting()
    if writer.status != .completed { throw writer.error ?? PhoneError(code: "io", text: "an unfinished video") }
  }

  /// H.264 in its High profile: the one format that YouTube, Instagram and
  /// TikTok all ask for and that every device plays. Pictures stay in their
  /// order, or the file would need a hidden start that some apps ignore.
  private static func encoded(_ look: Look) -> [String: Any] {
    [
      AVVideoCodecKey: AVVideoCodecType.h264,
      AVVideoWidthKey: look.width,
      AVVideoHeightKey: look.height,
      AVVideoCompressionPropertiesKey: [
        AVVideoAverageBitRateKey: look.bitRate,
        AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel,
        AVVideoExpectedSourceFrameRateKey: 30,
        AVVideoMaxKeyFrameIntervalDurationKey: 1,
        AVVideoAllowFrameReorderingKey: false,
      ] as [String: Any],
    ]
  }

  private static func moved(_ buffer: CMSampleBuffer, _ earlier: CMTime) -> CMSampleBuffer {
    guard earlier != .zero, let old = try? buffer.sampleTimingInfos() else { return buffer }
    let new = old.map {
      CMSampleTimingInfo(
        duration: $0.duration, presentationTimeStamp: CMTimeMaximum($0.presentationTimeStamp - earlier, .zero),
        decodeTimeStamp: $0.decodeTimeStamp.isValid ? $0.decodeTimeStamp - earlier : .invalid)
    }
    return (try? CMSampleBuffer(copying: buffer, withNewTiming: new)) ?? buffer
  }
}

extension PhoneError {
  /// The app left the screen in the middle of it: worth another try.
  static let interrupted = PhoneError(code: "interrupted", text: "the app left the screen")

  /// `AVError.operationInterrupted`, a name that only iOS has.
  fileprivate static func wasInterrupted(_ error: Error) -> Bool {
    (error as NSError).domain == AVFoundationErrorDomain && (error as NSError).code == -11_847
  }
}

/// Ends the making of a video from another thread.
final class Stop {
  private let lock = NSLock()
  private var reason: Error?

  func now(_ reason: Error) { lock.withLock { self.reason = self.reason ?? reason } }

  func check() throws {
    if let reason = lock.withLock({ reason }) { throw reason }
  }
}

/// Tells how far something is, at most a hundred times.
private final class Percent {
  private let tell: (Double) -> Void
  private var told = 0.0

  init(tell: @escaping (Double) -> Void) { self.tell = tell }

  func reached(_ done: Double) {
    guard done >= told + 0.01 else { return }
    told = done
    tell(done)
  }
}

/// Moves pictures and sound to a file side by side, each on its own thread.
private struct Copying {
  let writer: AVAssetWriter
  let stop: Stop

  /// Passes on what `change` makes of every buffer; `nil` leaves it out.
  /// Looks by itself whether the writer wants more: one that has failed, for
  /// example because the app left the screen, never asks again.
  func pass(
    _ source: AVAssetReaderOutput, to input: AVAssetWriterInput,
    _ change: @escaping (CMSampleBuffer) throws -> CMSampleBuffer?
  ) async throws {
    let queue = DispatchQueue(label: "joshua.video.copy", qos: .userInitiated)
    try await withCheckedThrowingContinuation { (done: CheckedContinuation<Void, Error>) in
      queue.async {
        let result = Result {
          while try autoreleasepool(invoking: { try next(source, input, change) }) {}
        }
        // The other one must not wait for this one.
        if case .failure(let error) = result { stop.now(error) }
        input.markAsFinished()
        done.resume(with: result)
      }
    }
  }

  private func next(
    _ source: AVAssetReaderOutput, _ input: AVAssetWriterInput, _ change: (CMSampleBuffer) throws -> CMSampleBuffer?
  ) throws -> Bool {
    try stop.check()
    guard let buffer = source.copyNextSampleBuffer() else { return false }
    guard let changed = try change(buffer) else { return true }
    while !input.isReadyForMoreMediaData, writer.status == .writing {
      try stop.check()
      usleep(1_000)
    }
    guard input.append(changed) else { throw writer.error ?? PhoneError(code: "io", text: "the video cannot be written") }
    return true
  }
}
