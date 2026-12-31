// The song's mix as a small file to share.
import AVFoundation

enum Sound {
  /// The best that AAC offers for two channels, as in the videos.
  static func aac(_ rate: CMTimeScale) -> [String: Any] {
    [
      AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: Double(rate), AVNumberOfChannelsKey: 2,
      AVEncoderBitRateKey: 320_000,
    ]
  }

  /// Writes the sound of a WAV file to an M4A file. After an error there is
  /// none. `progress` goes from 0 to 1.
  static func encode(_ sound: URL, _ url: URL, _ progress: @escaping (Double) -> Void) async throws {
    do { try await write(sound, url, progress) } catch {
      try? FileManager.default.removeItem(at: url)
      throw error
    }
  }

  private static func write(_ sound: URL, _ url: URL, _ progress: @escaping (Double) -> Void) async throws {
    let asset = AVURLAsset(url: sound)
    guard let track = try await asset.loadTracks(withMediaType: .audio).first else {
      throw PhoneError(code: "io", text: "a file without sound")
    }
    let (rate, range) = try await track.load(.naturalTimeScale, .timeRange)
    let reader = try AVAssetReader(asset: asset)
    let samples = AVAssetReaderTrackOutput(track: track, outputSettings: [AVFormatIDKey: kAudioFormatLinearPCM])
    let writer = try AVAssetWriter(outputURL: url, fileType: .m4a)
    writer.shouldOptimizeForNetworkUse = true
    let audio = AVAssetWriterInput(mediaType: .audio, outputSettings: aac(rate))
    reader.add(samples)
    writer.add(audio)
    guard reader.startReading(), writer.startWriting() else {
      throw reader.error ?? writer.error ?? PhoneError(code: "io", text: "nothing to encode")
    }
    writer.startSession(atSourceTime: .zero)
    let percent = Percent(tell: progress)
    let copying = Copying(writer: writer, stop: Stop())
    do {
      try await copying.pass(samples, to: audio) { piece in
        percent.reached(CMSampleBufferGetPresentationTimeStamp(piece).seconds / range.duration.seconds)
        return piece
      }
    } catch {
      writer.cancelWriting()
      throw error
    }
    if let error = reader.error { throw error }
    await writer.finishWriting()
    if writer.status != .completed { throw writer.error ?? PhoneError(code: "io", text: "an unfinished file") }
  }
}
