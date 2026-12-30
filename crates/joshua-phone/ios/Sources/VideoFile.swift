// The two things done with a video file: writing what the camera sees, and
// joining it with the sound afterwards. Nothing here knows the camera or the
// screen.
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

  /// Where a video of the film can begin so that it shows the moment `at`
  /// (the last key frame until then), and where the film ends.
  static func range(of film: URL, at: Double) async throws -> Range {
    let track = try await picture(of: AVURLAsset(url: film))
    let whole = try await track.load(.timeRange)
    let wanted = CMTime(seconds: max(at, 0), preferredTimescale: 90_000)
    guard let cursor = track.makeSampleCursor(presentationTimeStamp: wanted) else {
      throw PhoneError(code: "io", text: "a film that cannot be searched")
    }
    while !cursor.currentSampleSyncInfo.sampleIsFullSync.boolValue, cursor.stepInDecodeOrder(byCount: -1) == -1 {}
    return Range(from: cursor.presentationTimeStamp.seconds, to: whole.end.seconds)
  }

  /// Writes an MP4 file with the pictures of `film` from the key frame `from`
  /// on, as they are, and all of `sound`, which starts with them.
  static func join(film: URL, from: Double, sound: URL, to url: URL) async throws {
    let (filmAsset, soundAsset) = (AVURLAsset(url: film), AVURLAsset(url: sound))
    let filmTrack = try await picture(of: filmAsset)
    guard let soundTrack = try await soundAsset.loadTracks(withMediaType: .audio).first,
      let format = try await filmTrack.load(.formatDescriptions).first
    else { throw PhoneError(code: "io", text: "a file without sound") }

    let start = CMTime(seconds: from, preferredTimescale: 90_000)
    let filmReader = try AVAssetReader(asset: filmAsset)
    // A little earlier: rounding must not cost the key frame. The pictures
    // this brings along are left out below, for good: an app that ignores
    // hidden pictures at the start would play the sound out of time.
    let margin = CMTime(value: 1, timescale: 100)
    let begin = CMTimeMaximum(start - margin, .zero)
    filmReader.timeRange = CMTimeRange(start: begin, end: .positiveInfinity)
    let pictures = AVAssetReaderTrackOutput(track: filmTrack, outputSettings: nil)
    let soundReader = try AVAssetReader(asset: soundAsset)
    let samples = AVAssetReaderTrackOutput(track: soundTrack, outputSettings: [AVFormatIDKey: kAudioFormatLinearPCM])

    let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
    writer.shouldOptimizeForNetworkUse = true
    let video = AVAssetWriterInput(mediaType: .video, outputSettings: nil, sourceFormatHint: format)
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
    async let videoDone: Void = copy(pictures, to: video, from: begin, earlierBy: start)
    async let audioDone: Void = copy(samples, to: audio, from: .zero, earlierBy: .zero)
    _ = await (videoDone, audioDone)
    await writer.finishWriting()
    if let error = filmReader.error ?? soundReader.error ?? writer.error {
      try? FileManager.default.removeItem(at: url)
      throw error
    }
  }

  private static func copy(
    _ source: AVAssetReaderOutput, to: AVAssetWriterInput, from: CMTime, earlierBy: CMTime
  ) async {
    let queue = DispatchQueue(label: "joshua.video.copy", qos: .userInitiated)
    await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
      to.requestMediaDataWhenReady(on: queue) {
        while to.isReadyForMoreMediaData {
          let next = source.copyNextSampleBuffer()
          if let next, CMSampleBufferGetPresentationTimeStamp(next) < from { continue }
          guard let next, to.append(moved(next, earlierBy)) else {
            to.markAsFinished()
            return done.resume()
          }
        }
      }
    }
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
