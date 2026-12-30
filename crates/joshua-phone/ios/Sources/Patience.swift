import Foundation

/// How long to wait for a file provider. There is no limit to how long a big
/// file may take, but when nothing has moved for a while the answer is
/// `folder_offline`, and it is given even if the provider never comes back.
/// Whoever ends it first, the work or the clock, answers; the other is ignored.
final class Patience {
  private let lock = NSLock()
  private let timer = DispatchSource.makeTimerSource(queue: .main)
  private var ended = false
  private var quietSecs = 0
  private var limitSecs: Int

  /// `everySecond` runs on the main thread and may call `moved`.
  init(limitSecs: Int, everySecond: @escaping () -> Void = {}, gaveUp: @escaping () -> Void) {
    self.limitSecs = limitSecs
    // Counts seconds the app was running for: a suspended app is not a slow
    // provider.
    timer.schedule(deadline: .now() + 1, repeating: 1)
    timer.setEventHandler { [self] in
      everySecond()
      if isTooLong() { end(gaveUp) }
    }
    timer.resume()
  }

  private func isTooLong() -> Bool {
    lock.withLock {
      quietSecs += 1
      return quietSecs > limitSecs
    }
  }

  /// Something arrived. A provider that says so once is expected to go on,
  /// so from then on `limitSecs` can be shorter.
  func moved(limitSecs: Int? = nil) {
    lock.withLock {
      quietSecs = 0
      self.limitSecs = limitSecs ?? self.limitSecs
    }
  }

  /// Runs `work` unless it is over, and nothing can end it meanwhile.
  func ifWaiting<T>(_ work: () throws -> T) throws -> T {
    try lock.withLock {
      if ended { throw PhoneError.folderOffline }
      return try work()
    }
  }

  func end(_ answer: () -> Void) {
    let first = lock.withLock {
      defer { ended = true }
      return !ended
    }
    guard first else { return }
    timer.cancel()
    answer()
  }
}
