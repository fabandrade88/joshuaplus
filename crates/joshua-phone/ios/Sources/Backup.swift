// Which files stay out of iCloud Backup.
import Foundation

enum Backup {
  /// The separated instruments and the separation engine are large and the
  /// app can make or download them again. The imported songs and the
  /// recordings are backed up: the user may have no other copy.
  static func keepRemakeableFilesOut() {
    DispatchQueue.global(qos: .utility).async {
      let files = FileManager.default
      if let documents = files.urls(for: .documentDirectory, in: .userDomainMask).first {
        let songs = documents.appendingPathComponent("songs", isDirectory: true)
        let found = try? files.contentsOfDirectory(at: songs, includingPropertiesForKeys: nil, options: .skipsHiddenFiles)
        for song in found ?? [] {
          exclude(song.appendingPathComponent("stems", isDirectory: true))
        }
      }
      if let support = files.urls(for: .applicationSupportDirectory, in: .userDomainMask).first,
        let identifier = Bundle.main.bundleIdentifier
      {
        exclude(support.appendingPathComponent(identifier).appendingPathComponent("models", isDirectory: true))
      }
    }
  }

  private static func exclude(_ directory: URL) {
    var directory = directory
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    if (try? directory.checkResourceIsReachable()) == true {
      try? directory.setResourceValues(values)
    }
  }
}
