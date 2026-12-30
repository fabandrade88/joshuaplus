// The song on the lock screen and in Control Center, and the buttons there,
// on headphones and in cars.
import MediaPlayer
import UIKit

/// Used on the main thread only.
final class NowPlaying {
  struct Song: Decodable {
    let title: String
    let artist: String?
    let cover: String?
    let durationSecs: Double
    let positionSecs: Double
    let speed: Double
    let playing: Bool
  }

  private var info: MPNowPlayingInfoCenter { .default() }
  private var remote: MPRemoteCommandCenter { .shared() }
  private var artwork: (path: String, image: MPMediaItemArtwork)?
  private var song: Song?
  var isPlaying: Bool { song?.playing ?? false }
  var hasNext = false {
    didSet { remote.nextTrackCommand.isEnabled = song != nil && hasNext }
  }

  func start(_ send: @escaping (Event) -> Void) {
    let buttons: [(MPRemoteCommand, Event)] = [
      (remote.playCommand, .play), (remote.pauseCommand, .pause), (remote.togglePlayPauseCommand, .toggle),
      (remote.nextTrackCommand, .next), (remote.previousTrackCommand, .previous),
    ]
    for (button, event) in buttons {
      button.addTarget { _ in
        send(event)
        return .success
      }
    }
    remote.changePlaybackPositionCommand.addTarget { event in
      guard let event = event as? MPChangePlaybackPositionCommandEvent else { return .commandFailed }
      send(.seek(event.positionTime))
      return .success
    }
    show(nil)
  }

  func show(_ song: Song?) {
    self.song = song
    for button in [
      remote.playCommand, remote.pauseCommand, remote.togglePlayPauseCommand, remote.previousTrackCommand,
      remote.changePlaybackPositionCommand,
    ] {
      button.isEnabled = song != nil
    }
    remote.nextTrackCommand.isEnabled = song != nil && hasNext
    guard let song else {
      artwork = nil
      info.nowPlayingInfo = nil
      return
    }
    var shown: [String: Any] = [
      MPMediaItemPropertyTitle: song.title,
      MPMediaItemPropertyPlaybackDuration: song.durationSecs,
      MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.audio.rawValue,
      MPNowPlayingInfoPropertyElapsedPlaybackTime: song.positionSecs,
      MPNowPlayingInfoPropertyDefaultPlaybackRate: song.speed,
      MPNowPlayingInfoPropertyPlaybackRate: song.playing ? song.speed : 0.0,
    ]
    shown[MPMediaItemPropertyArtist] = song.artist
    shown[MPMediaItemPropertyArtwork] = picture(song.cover)
    info.nowPlayingInfo = shown
  }

  private func picture(_ path: String?) -> MPMediaItemArtwork? {
    guard let path else { return nil }
    if artwork?.path != path {
      artwork = UIImage(contentsOfFile: path).map { image in
        (path, MPMediaItemArtwork(boundsSize: image.size) { _ in image })
      }
    }
    return artwork?.image
  }
}
