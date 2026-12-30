// The list iOS itself has for choosing a microphone, the same as in the
// Control Centre. It gets its way where an app does not: with two USB devices
// iOS may ignore the input an app asks for.
import AVFAudio
import AVKit
import UIKit

@available(iOS 26, *)
final class InputPicker: NSObject, AVInputPickerInteraction.Delegate {
  private let picker = AVInputPickerInteraction(audioSession: .sharedInstance())
  private weak var view: UIView?
  private var closed: (() -> Void)?

  /// `closed` is called once the list is gone, whatever was chosen.
  func present(over view: UIView, _ closed: @escaping () -> Void) {
    self.view = view
    self.closed = closed
    picker.delegate = self
    view.addInteraction(picker)
    picker.present()
  }

  func inputPickerInteractionDidEndDismissing(_ inputPickerInteraction: AVInputPickerInteraction) {
    view?.removeInteraction(picker)
    closed?()
    closed = nil
  }
}
