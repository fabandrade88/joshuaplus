// What shows where the interface has not drawn yet.
import UIKit
import WebKit

extension UIColor {
  /// The background of the interface (`--bg` in `app/src/app.css`).
  static let interface = UIColor(red: 0x12 / 255, green: 0x12 / 255, blue: 0x12 / 255, alpha: 1)
}

extension WKWebView {
  func setBackground(_ color: UIColor) {
    backgroundColor = color
    scrollView.backgroundColor = color
  }
}
