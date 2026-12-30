import UIKit

/// The system's sheet to send a file to another app, a person or a folder.
enum ShareSheet {
  /// Answers when the sheet is closed, whatever the user did with it.
  static func present(_ file: URL, over host: UIViewController?, _ done: @escaping (Result<Nothing, Error>) -> Void) {
    guard let host else {
      return done(.failure(PhoneError(code: "unavailable", text: "no screen to show the sheet on")))
    }
    let sheet = UIActivityViewController(activityItems: [file], applicationActivities: nil)
    sheet.completionWithItemsHandler = { activity, completed, _, error in
      // Cancelling one of the choices leaves the sheet open for another.
      if activity != nil, !completed, error == nil, sheet.presentingViewController != nil { return }
      done(.success(Nothing()))
    }
    // An iPad shows the sheet as a bubble, which has to point somewhere.
    if let bubble = sheet.popoverPresentationController {
      bubble.sourceView = host.view
      bubble.sourceRect = CGRect(x: host.view.bounds.midX, y: host.view.bounds.midY, width: 0, height: 0)
      bubble.permittedArrowDirections = []
    }
    host.present(sheet, animated: true)
  }
}
