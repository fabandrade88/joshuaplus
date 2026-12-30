// What the iPhone tells Rust without being asked.
import Tauri
import UIKit

/// `native.rs` reads these messages.
enum Event {
  case play, pause, toggle, next, previous
  case seek(Double)
  /// The app went to the background, or came back.
  case visible(Bool)
  /// Filming ended without anybody asking.
  case cameraStopped
  /// A line for the log.
  case note(String)

  var message: JsonObject {
    switch self {
    case .play: return ["command": "play"]
    case .pause: return ["command": "pause"]
    case .toggle: return ["command": "toggle"]
    case .next: return ["command": "next"]
    case .previous: return ["command": "previous"]
    case .seek(let seconds): return ["command": "seek", "seconds": seconds]
    case .visible(let visible): return ["visible": visible]
    case .cameraStopped: return ["camera": "stopped"]
    case .note(let text): return ["note": text]
    }
  }
}

/// Whether somebody can see the app.
enum Visibility {
  static func start(_ send: @escaping (Event) -> Void, hidden: @escaping () -> Void) {
    let center = NotificationCenter.default
    send(.visible(UIApplication.shared.applicationState != .background))
    center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
      send(.visible(false))
      hidden()
      Backup.keepRemakeableFilesOut()
    }
    center.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { _ in
      send(.visible(true))
    }
  }
}
