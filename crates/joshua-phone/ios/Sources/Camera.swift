// The phone's camera: its picture lies behind the interface, which leaves
// room for it, and is filmed while a take is recorded. The camera never
// touches the sound; the recorder has it, from whatever input the user chose.
import AVFoundation
import AVKit
import UIKit
import WebKit

final class Camera: NSObject {
  private let session = AVCaptureSession()
  private let output = AVCaptureVideoDataOutput()
  /// Starting and changing the camera takes a while.
  private let control = DispatchQueue(label: "joshua.camera", qos: .userInitiated)
  /// Everything about the film happens here, picture by picture.
  private let pictures = DispatchQueue(label: "joshua.camera.pictures", qos: .userInitiated)
  private var film: Film?
  private var waiting: (url: URL, done: (Result<CMTime, Error>) -> Void)?
  /// Main thread only.
  private var preview: Preview?
  private var rotation: [NSKeyValueObservation] = []
  private var coordinator: AnyObject?
  private var observers: [NSObjectProtocol] = []
  /// The film ended without anybody asking.
  var onStopped: () -> Void = {}

  struct Opened: Encodable {
    let front: Bool
    let canFlip: Bool
  }

  private static func device(front: Bool) -> AVCaptureDevice? {
    AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: front ? .front : .back)
  }

  // MARK: Opening and closing

  /// Shows the camera behind `webview`, or changes to the other one. Asks the
  /// user for it the first time.
  func open(front: Bool, behind webview: WKWebView?, _ done: @escaping (Result<Opened, Error>) -> Void) {
    AVCaptureDevice.requestAccess(for: .video) { [self] allowed in
      guard allowed else { return done(.failure(PhoneError(code: "camera_denied", text: "the camera is not allowed"))) }
      control.async { [self] in
        let result = Result { try start(front: front) }
        guard case .success(let device) = result else {
          return done(result.map { _ in Opened(front: front, canFlip: false) })
        }
        DispatchQueue.main.async { [self] in
          show(device, behind: webview)
          let other = Camera.device(front: device.position != .front)
          done(.success(Opened(front: device.position == .front, canFlip: other != nil)))
        }
      }
    }
  }

  private func start(front: Bool) throws -> AVCaptureDevice {
    guard let device = Camera.device(front: front) ?? Camera.device(front: !front) else {
      throw PhoneError(code: "no_camera", text: "no camera on this device")
    }
    let input = try AVCaptureDeviceInput(device: device)
    session.beginConfiguration()
    // The sound belongs to the recorder: see `SoundSession`.
    session.automaticallyConfiguresApplicationAudioSession = false
    session.inputs.forEach(session.removeInput)
    session.sessionPreset = .high
    guard session.canAddInput(input) else {
      session.commitConfiguration()
      throw PhoneError(code: "no_camera", text: "the camera cannot be used now")
    }
    session.addInput(input)
    if session.canSetSessionPreset(.hd1920x1080) { session.sessionPreset = .hd1920x1080 }
    if session.outputs.isEmpty, session.canAddOutput(output) {
      output.videoSettings = [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
      ]
      output.setSampleBufferDelegate(self, queue: pictures)
      session.addOutput(output)
    }
    session.commitConfiguration()
    steady(device)
    if !session.isRunning { session.startRunning() }
    return device
  }

  /// 30 pictures a second, also when it is dark: a musician moves.
  private func steady(_ device: AVCaptureDevice) {
    let thirty = CMTime(value: 1, timescale: 30)
    let fits = device.activeFormat.videoSupportedFrameRateRanges.contains {
      $0.minFrameDuration <= thirty && thirty <= $0.maxFrameDuration
    }
    guard fits, (try? device.lockForConfiguration()) != nil else { return }
    device.activeVideoMinFrameDuration = thirty
    device.activeVideoMaxFrameDuration = thirty
    device.unlockForConfiguration()
  }

  private func show(_ device: AVCaptureDevice, behind webview: WKWebView?) {
    if preview == nil, let webview, let below = webview.superview {
      let view = Preview(frame: webview.frame)
      view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
      view.backgroundColor = .black
      view.picture.videoGravity = .resizeAspect
      view.picture.session = session
      below.insertSubview(view, belowSubview: webview)
      preview = view
      Camera.letThrough(webview, true)
    }
    observe()
    follow(device)
  }

  /// The interface has to be transparent where the picture is to be seen.
  private static func letThrough(_ webview: WKWebView, _ on: Bool) {
    webview.isOpaque = !on
    webview.backgroundColor = on ? .clear : .systemBackground
    webview.scrollView.backgroundColor = on ? .clear : .systemBackground
  }

  func close(_ webview: WKWebView?, _ done: @escaping () -> Void) {
    DispatchQueue.main.async { [self] in
      rotation = []
      coordinator = nil
      observers.forEach(NotificationCenter.default.removeObserver)
      observers = []
      preview?.removeFromSuperview()
      preview = nil
      if let webview { Camera.letThrough(webview, false) }
      control.async { [self] in
        if session.isRunning { session.stopRunning() }
        done()
      }
    }
  }

  // MARK: Which way is up

  /// The preview follows the screen. The film follows the phone itself, so
  /// that it is upright with the rotation of the screen locked too. A film
  /// that has begun keeps its shape.
  private func follow(_ device: AVCaptureDevice) {
    rotation = []
    guard let preview else { return }
    if #available(iOS 17, *) {
      let angles = AVCaptureDevice.RotationCoordinator(device: device, previewLayer: preview.picture)
      coordinator = angles
      rotation = [
        angles.observe(\.videoRotationAngleForHorizonLevelPreview, options: .initial) { [weak self] angles, _ in
          Camera.turn(self?.preview?.picture.connection, angles.videoRotationAngleForHorizonLevelPreview)
        },
        angles.observe(\.videoRotationAngleForHorizonLevelCapture, options: .initial) { [weak self] angles, _ in
          let angle = angles.videoRotationAngleForHorizonLevelCapture
          self?.pictures.async { self?.turnFilm(angle) }
        },
      ]
    } else {
      preview.onLayout = { [weak self] orientation in
        self?.preview?.picture.connection?.videoOrientation = orientation
        self?.pictures.async {
          guard let self, self.film == nil, self.waiting == nil else { return }
          self.output.connection(with: .video)?.videoOrientation = orientation
        }
      }
      preview.setNeedsLayout()
    }
  }

  @available(iOS 17, *)
  private func turnFilm(_ angle: CGFloat) {
    if film == nil, waiting == nil { Camera.turn(output.connection(with: .video), angle) }
  }

  @available(iOS 17, *)
  private static func turn(_ connection: AVCaptureConnection?, _ angle: CGFloat) {
    guard let connection, connection.isVideoRotationAngleSupported(angle) else { return }
    connection.videoRotationAngle = angle
  }

  // MARK: Filming

  /// Films into a new file, and answers with the time of the first picture
  /// on the clock that `hostTime` reads.
  func film(to url: URL, _ done: @escaping (Result<Double, Error>) -> Void) {
    pictures.async { [self] in
      guard film == nil, waiting == nil, session.isRunning else {
        return done(.failure(PhoneError(code: "unavailable", text: "the camera is not ready")))
      }
      waiting = (
        url,
        { [session] result in
          done(
            result.map { time in
              let clock = session.synchronizationClock ?? CMClockGetHostTimeClock()
              return clock.convertTime(time, to: CMClockGetHostTimeClock()).seconds
            })
        }
      )
      pictures.asyncAfter(deadline: .now() + 3) { [weak self] in
        guard let late = self?.waiting, late.url == url else { return }
        self?.waiting = nil
        late.done(.failure(PhoneError(code: "unavailable", text: "the camera delivers no picture")))
      }
    }
  }

  func stopFilm(_ done: @escaping (Result<Film.Count, Error>) -> Void) {
    pictures.async { [self] in
      guard let film else { return done(.failure(PhoneError(code: "unavailable", text: "nothing is filmed"))) }
      self.film = nil
      film.finish(done)
    }
  }

  static func hostTime() -> Double { CMClockGetTime(CMClockGetHostTimeClock()).seconds }

  /// A call, another app in front or a locked phone takes the camera away.
  private func observe() {
    guard observers.isEmpty else { return }
    let names = [AVCaptureSession.wasInterruptedNotification, AVCaptureSession.runtimeErrorNotification]
    observers = names.map { name in
      NotificationCenter.default.addObserver(forName: name, object: session, queue: nil) { [weak self] _ in
        self?.pictures.async { if self?.film != nil { self?.onStopped() } }
      }
    }
  }
}

extension Camera: AVCaptureVideoDataOutputSampleBufferDelegate {
  func captureOutput(_: AVCaptureOutput, didDrop _: CMSampleBuffer, from _: AVCaptureConnection) {
    film?.missed()
  }

  func captureOutput(_: AVCaptureOutput, didOutput picture: CMSampleBuffer, from _: AVCaptureConnection) {
    if let film {
      if !film.add(picture) { onStopped() }
    } else if let (url, done) = waiting {
      waiting = nil
      done(
        Result {
          let new = try Film(url, first: picture)
          film = new
          return new.start
        })
    }
  }
}

/// What the camera sees, as large as it fits.
private final class Preview: UIView {
  override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
  // The class above makes it one.
  var picture: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
  /// Before iOS 17: called when the screen may have turned.
  var onLayout: ((AVCaptureVideoOrientation) -> Void)?

  override func layoutSubviews() {
    super.layoutSubviews()
    switch window?.windowScene?.interfaceOrientation {
    case .landscapeLeft: onLayout?(.landscapeLeft)
    case .landscapeRight: onLayout?(.landscapeRight)
    case .portraitUpsideDown: onLayout?(.portraitUpsideDown)
    default: onLayout?(.portrait)
    }
  }
}

/// The system's video player, over the app.
enum Watch {
  static func present(_ file: URL, over host: UIViewController?) throws {
    guard let host else { throw PhoneError(code: "unavailable", text: "no screen to show the video on") }
    let screen = AVPlayerViewController()
    // It must not show up on the lock screen in place of the song.
    screen.updatesNowPlayingInfoCenter = false
    let player = AVPlayer(url: file)
    screen.player = player
    host.present(screen, animated: true) { player.play() }
  }
}
