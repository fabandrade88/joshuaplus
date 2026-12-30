import UIKit

/// One file on its way out of a picked folder.
///
/// `UIDocument` waits for the file provider like a file coordinator does, and
/// it is the only thing on iOS that also tells how far a download is.
final class IncomingFile: UIDocument {
  private let root: URL
  private let args: Folders.CopyArgs
  private let to: URL
  private var patience: Patience?
  private var downloaded = 0.0
  private var created = false
  private var failure: Error?

  init(_ args: Folders.CopyArgs, in root: URL) {
    self.root = root
    self.args = args
    to = URL(fileURLWithPath: args.to)
    super.init(fileURL: root.appendingPathComponent(args.path, isDirectory: false))
  }

  /// Answers once, whatever the provider does. `closed` is called when iOS
  /// has really finished with the file, which can be much later or never.
  func fetch(_ done: @escaping (Result<Nothing, Error>) -> Void, closed: @escaping () -> Void) {
    // Some providers do not say how far they are; those get more time.
    let patience = Patience(limitSecs: args.silentSecs, everySecond: { [weak self] in self?.lookAtDownload() }) {
      [self] in
      progress?.cancel()
      finish(.failure(PhoneError.folderOffline), done)
    }
    self.patience = patience
    open { [self] opened in
      let result: Result<Nothing, Error> =
        opened && failure == nil
        ? .success(Nothing())
        : .failure(PhoneError.about(failure ?? CocoaError(.fileReadUnknown), missing: .fileGone))
      patience.end { finish(result, done) }
      if opened { close { _ in closed() } } else { closed() }
    }
  }

  private func finish(_ result: Result<Nothing, Error>, _ done: (Result<Nothing, Error>) -> Void) {
    // Half a song is of no use. Only this file: `to` did not exist before.
    if case .failure = result, created { try? FileManager.default.removeItem(at: to) }
    done(result)
  }

  private func lookAtDownload() {
    guard let now = progress?.fractionCompleted, now != downloaded else { return }
    downloaded = now
    patience?.moved(limitSecs: args.quietSecs)
  }

  /// The file is here. Called by `UIDocument` on a queue of its own.
  override func read(from url: URL) throws {
    do {
      try Folders.check(url, in: root, maxBytes: args.maxBytes)
      try copy(url)
    } catch {
      failure = error
      throw error
    }
  }

  private func copy(_ url: URL) throws {
    guard let patience else { return }
    let from = try FileHandle(forReadingFrom: url)
    defer { try? from.close() }
    let copy = try patience.ifWaiting {
      try Data().write(to: to, options: .withoutOverwriting)
      created = true
      return try FileHandle(forWritingTo: to)
    }
    defer { try? copy.close() }
    var left = args.maxBytes
    while let part = try from.read(upToCount: 1 << 20), !part.isEmpty {
      left -= part.count
      if left < 0 { throw PhoneError.tooLarge }
      try patience.ifWaiting {}
      try copy.write(contentsOf: part)
      patience.moved(limitSecs: args.quietSecs)
    }
  }

  override func handleError(_ error: Error, userInteractionPermitted: Bool) {
    failure = failure ?? error
    finishedHandlingError(error, recovered: false)
  }
}
