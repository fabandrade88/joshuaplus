// Folders of other apps (iCloud Drive, On My iPhone, a USB disk, any file
// provider) that the user let Joshua+ read. See Apple's "Providing access to
// directories".
import FileProvider
import Foundation
import UIKit
import UniformTypeIdentifiers

final class Folders: NSObject {
  struct FolderArgs: Decodable { let bookmark: String }

  /// The limits come from Rust, which applies the same ones on a computer.
  struct ListArgs: Decodable {
    let bookmark: String
    let extensions: Set<String>
    /// Folders inside folders; the chosen one counts as 0.
    let maxDepth: Int
    let maxFiles: Int
    let maxEntries: Int
    /// Give up when nothing has moved for so long.
    let quietSecs: Int
  }

  struct CopyArgs: Decodable {
    let bookmark: String
    let path: String
    let to: String
    let maxBytes: Int
    /// Give up when nothing has moved for so long.
    let quietSecs: Int
    /// The same while the provider has not said anything yet.
    let silentSecs: Int
  }

  struct Folder: Encodable {
    let bookmark: String
    let name: String
  }

  struct File: Encodable {
    let path: String
    let bytes: Int
    let modifiedUnix: Int
  }

  private let queue = DispatchQueue(label: "joshua.folders", qos: .userInitiated, attributes: .concurrent)
  private var answer: ((Result<Folder?, Error>) -> Void)?

  // MARK: Choosing

  func pick(over host: UIViewController?, _ done: @escaping (Result<Folder?, Error>) -> Void) {
    guard let host, answer == nil else {
      return done(.failure(PhoneError(code: "unavailable", text: "another sheet is open")))
    }
    answer = done
    let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.folder])
    picker.delegate = self
    picker.modalPresentationStyle = .fullScreen
    host.present(picker, animated: true)
  }

  private func finish(_ result: Result<Folder?, Error>) {
    answer?(result)
    answer = nil
  }

  private func remember(_ url: URL) throws -> Folder {
    let bookmark = try url.bookmarkData(options: .minimalBookmark, includingResourceValuesForKeys: nil, relativeTo: nil)
    let name = try? url.resourceValues(forKeys: [.localizedNameKey]).localizedName
    return Folder(bookmark: bookmark.base64EncodedString(), name: name ?? url.lastPathComponent)
  }

  // MARK: Reading

  /// A new bookmark if the old one is out of date (the folder was moved or
  /// renamed), which still works but may stop doing so.
  func renew(_ args: FolderArgs, _ done: @escaping (Result<Folder?, Error>) -> Void) {
    queue.async { [self] in
      done(
        Result {
          let (root, stale) = try open(args.bookmark)
          defer { root.stopAccessingSecurityScopedResource() }
          return stale ? try remember(root) : nil
        })
    }
  }

  /// Reads through a file coordinator, which waits until the provider has the
  /// contents of the folder.
  func list(_ args: ListArgs, _ done: @escaping (Result<[File], Error>) -> Void) {
    let coordinator = NSFileCoordinator()
    let patience = Patience(limitSecs: args.quietSecs) {
      coordinator.cancel()
      done(.failure(PhoneError.folderOffline))
    }
    queue.async { [self] in
      let result = Result {
        let (root, _) = try open(args.bookmark)
        defer { root.stopAccessingSecurityScopedResource() }
        var failure: NSError?
        var found: Result<[File], Error>?
        coordinator.coordinate(readingItemAt: root, options: .withoutChanges, error: &failure) { root in
          found = Result { try Self.walk(root, args, patience) }
        }
        do {
          if let found { return try found.get() }
          throw failure ?? CocoaError(.fileReadUnknown)
        } catch {
          throw PhoneError.about(error, missing: .folderDenied)
        }
      }
      patience.end { done(result) }
    }
  }

  /// Several files may be on their way at the same time.
  func copy(_ args: CopyArgs, _ done: @escaping (Result<Nothing, Error>) -> Void) {
    queue.async { [self] in
      do {
        let (root, _) = try open(args.bookmark)
        DispatchQueue.main.async {
          IncomingFile(args, in: root).fetch(done) { root.stopAccessingSecurityScopedResource() }
        }
      } catch {
        done(.failure(error))
      }
    }
  }

  /// The folder behind a bookmark, which the app may read until it says stop,
  /// and whether the bookmark is out of date.
  private func open(_ bookmark: String) throws -> (URL, Bool) {
    var stale = false
    guard let data = Data(base64Encoded: bookmark),
      let root = try? URL(resolvingBookmarkData: data, options: .withoutUI, relativeTo: nil, bookmarkDataIsStale: &stale),
      root.startAccessingSecurityScopedResource()
    else { throw PhoneError.folderDenied }
    return (root, stale)
  }

  private static let keys: Set<URLResourceKey> = [
    .isDirectoryKey, .isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey, .contentModificationDateKey,
  ]

  /// The audio files below `root`. Links are not followed.
  static func walk(_ root: URL, _ args: ListArgs, _ patience: Patience) throws -> [File] {
    var failure: Error?
    // An unreadable folder inside is left out; an unreadable root is an error.
    // Packages (projects of other music apps) look like files to the user.
    let items = FileManager.default.enumerator(
      at: root, includingPropertiesForKeys: Array(keys), options: .skipsPackageDescendants
    ) { url, error in
      if url.standardizedFileURL == root.standardizedFileURL { failure = error }
      return true
    }
    guard let items else { throw PhoneError.folderDenied }
    var files: [File] = []
    var seen = 0
    for case let item as URL in items {
      seen += 1
      try patience.ifWaiting {}
      patience.moved()
      if seen > args.maxEntries || files.count >= args.maxFiles { break }
      guard let found = try? item.resourceValues(forKeys: keys) else { continue }
      let level = items.level
      if found.isDirectory == true {
        if level > args.maxDepth || item.lastPathComponent.hasPrefix(".") { items.skipDescendants() }
        continue
      }
      guard let url = realName(of: item), found.isRegularFile == true, found.isSymbolicLink != true,
        args.extensions.contains(url.pathExtension.lowercased())
      else { continue }
      let values = url == item ? found : promised(url)
      files.append(
        File(
          path: url.pathComponents.suffix(level).joined(separator: "/"),
          bytes: values?.fileSize ?? 0,
          modifiedUnix: max(0, Int(values?.contentModificationDate?.timeIntervalSince1970 ?? 0))))
    }
    if let failure { throw failure }
    return files
  }

  /// Before iOS 18, `Song.mp3` that is only in the cloud lies in the folder as
  /// `.Song.mp3.icloud`. Other hidden files have no name to show.
  private static func realName(of item: URL) -> URL? {
    let name = item.lastPathComponent
    guard name.hasPrefix(".") else { return item }
    guard item.pathExtension == "icloud" else { return nil }
    let real = String(name.dropFirst().dropLast(".icloud".count))
    return real.isEmpty || real.hasPrefix(".") ? nil : item.deletingLastPathComponent().appendingPathComponent(real)
  }

  /// Size and date of a file that has not arrived yet.
  private static func promised(_ url: URL) -> URLResourceValues? {
    try? url.promisedItemResourceValues(forKeys: [.fileSizeKey, .contentModificationDateKey])
  }

  /// Only a real file, inside the folder, of a size we accept.
  static func check(_ file: URL, in root: URL, maxBytes: Int) throws {
    let values = try file.resourceValues(forKeys: keys)
    let inside = file.resolvingSymlinksInPath().path.hasPrefix(root.resolvingSymlinksInPath().path + "/")
    guard values.isRegularFile == true, values.isSymbolicLink != true, inside else {
      throw PhoneError(code: "not_a_regular_file", text: "not a file of the folder")
    }
    if values.fileSize ?? 0 > maxBytes { throw PhoneError.tooLarge }
  }
}

extension Folders: UIDocumentPickerDelegate {
  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    guard let url = urls.first else { return finish(.success(nil)) }
    let allowed = url.startAccessingSecurityScopedResource()
    defer { if allowed { url.stopAccessingSecurityScopedResource() } }
    let own = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
    if let own, Self.overlap(own, url) {
      return finish(.failure(PhoneError(code: "nested_workspace", text: "the app's own library")))
    }
    finish(Result { try remember(url) })
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    finish(.success(nil))
  }

  static func overlap(_ a: URL, _ b: URL) -> Bool {
    let a = a.resolvingSymlinksInPath().path + "/"
    let b = b.resolvingSymlinksInPath().path + "/"
    return a.hasPrefix(b) || b.hasPrefix(a)
  }
}

extension PhoneError {
  static let folderDenied = PhoneError(code: "folder_denied", text: "the folder cannot be opened")
  static let folderOffline = PhoneError(code: "folder_offline", text: "the file provider did not answer")
  static let tooLarge = PhoneError(code: "too_large", text: "larger than the app accepts")
  static let fileGone = PhoneError(code: "file_gone", text: "the file is no longer in the folder")

  /// What a failed read means to the user.
  static func about(_ error: Error, missing: PhoneError) -> Error {
    if error is PhoneError { return error }
    if let error = error as? NSFileProviderError {
      switch error.code {
      case .noSuchItem: return missing
      case .notAuthenticated, .providerNotFound: return folderDenied
      default: return folderOffline
      }
    }
    guard let error = error as? CocoaError else {
      return (error as NSError).domain == NSURLErrorDomain ? folderOffline : error
    }
    switch error.code {
    case .fileNoSuchFile, .fileReadNoSuchFile: return missing
    case .fileReadNoPermission: return folderDenied
    case .userCancelled, .ubiquitousFileUnavailable, .ubiquitousFileUbiquityServerNotAvailable,
      .ubiquitousFileNotUploadedDueToQuota:
      return folderOffline
    default:
      // The provider's own reason is one level deeper.
      if let cause = error.userInfo[NSUnderlyingErrorKey] as? Error { return about(cause, missing: missing) }
      return error
    }
  }
}
