// Draws a film the way the user wants it in the video: the part of the
// picture that is kept, and the texts on it. Where everything goes is decided
// in Rust (`joshua_core::video_edit`), in pixels from the top left.
import AVFoundation
import CoreImage
import CoreText
import ImageIO

struct Look: Decodable {
  let crop: Area
  let width: Int
  let height: Int
  let bitRate: Int
  let overlay: Overlay?

  struct Overlay: Decodable {
    let shade: [Shade]
    let cover: Cover?
    let bar: Area?
    let lines: [Line]
  }

  struct Area: Decodable {
    let x, y, width, height: Double

    /// The same place in a picture that counts from the bottom, as Core
    /// Graphics and Core Image do.
    func upwards(in height: Double) -> CGRect {
      CGRect(x: x, y: height - y - self.height, width: width, height: self.height)
    }
  }

  struct Shade: Decodable { let at, alpha: Double }

  struct Cover: Decodable {
    let path: String
    let area: Area
    let radius: Double
  }

  struct Line: Decodable {
    let text: String
    let x, baseline, width, size, alpha: Double
    let bold: Bool
  }
}

final class Painter {
  /// The colours of film and video are the same, so nothing converts them:
  /// what the user did not change looks as it was filmed.
  private static let context = CIContext(options: [
    .workingColorSpace: NSNull(), .outputColorSpace: NSNull(), .cacheIntermediates: false,
  ])
  private static let colours = [
    (kCVImageBufferColorPrimariesKey, kCVImageBufferColorPrimaries_ITU_R_709_2),
    (kCVImageBufferTransferFunctionKey, kCVImageBufferTransferFunction_ITU_R_709_2),
    (kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_709_2),
  ]

  private let look: Look
  /// The same on every picture, so it is drawn once.
  private let overlay: CIImage?
  private var pool: CVPixelBufferPool?

  init(_ look: Look) {
    self.look = look
    overlay = look.overlay.flatMap { $0.drawn(look.width, look.height) }.map { CIImage(cgImage: $0) }
  }

  func paint(_ film: CIImage) -> CIImage {
    let kept = look.crop.upwards(in: film.extent.height)
    let size = CGRect(x: 0, y: 0, width: look.width, height: look.height)
    var picture = film
    if kept.size != size.size {
      // Repeating the edge keeps it from fading into the black around it.
      let scale = size.height / kept.height
      picture = film.cropped(to: kept).clampedToExtent()
        .transformed(by: CGAffineTransform(translationX: -kept.minX, y: -kept.minY))
        .applyingFilter(
          "CILanczosScaleTransform",
          parameters: [kCIInputScaleKey: scale, kCIInputAspectRatioKey: size.width / kept.width / scale])
    } else if kept.origin != .zero {
      picture = film.transformed(by: CGAffineTransform(translationX: -kept.minX, y: -kept.minY))
    }
    return (overlay.map { $0.composited(over: picture) } ?? picture).cropped(to: size)
  }

  /// The picture of a film as a new one, with the time of the old.
  func paint(_ sample: CMSampleBuffer) throws -> CMSampleBuffer {
    guard let old = CMSampleBufferGetImageBuffer(sample), let new = blank() else {
      throw PhoneError(code: "io", text: "no picture to draw on")
    }
    for (key, usual) in Painter.colours {
      CVBufferSetAttachment(new, key, CVBufferCopyAttachment(old, key, nil) ?? usual, .shouldPropagate)
    }
    let target = CIRenderDestination(pixelBuffer: new)
    target.colorSpace = nil
    // Waits for the graphics chip, and says so if it refused, as it does
    // when nobody sees the app.
    _ = try Painter.context.startTask(toRender: paint(CIImage(cvPixelBuffer: old)), to: target).waitUntilCompleted()
    return try CMSampleBuffer(
      imageBuffer: new, formatDescription: CMVideoFormatDescription(imageBuffer: new),
      sampleTiming: try sample.sampleTimingInfo(at: 0))
  }

  private func blank() -> CVPixelBuffer? {
    if pool == nil {
      let wanted: [CFString: Any] = [
        kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
        kCVPixelBufferWidthKey: look.width, kCVPixelBufferHeightKey: look.height,
        kCVPixelBufferIOSurfacePropertiesKey: [CFString: Any](), kCVPixelBufferMetalCompatibilityKey: true,
      ]
      CVPixelBufferPoolCreate(nil, nil, wanted as CFDictionary, &pool)
    }
    var buffer: CVPixelBuffer?
    if let pool { CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer) }
    return buffer
  }

  /// What the video shows at `at` seconds of the film, as a JPEG file with
  /// `side` pixels at most.
  static func still(of film: URL, at: Double, look: Look?, side: Double) async throws -> Data {
    let films = AVAssetImageGenerator(asset: AVURLAsset(url: film))
    films.requestedTimeToleranceBefore = .zero
    films.requestedTimeToleranceAfter = .zero
    let filmed = CIImage(cgImage: try await films.image(at: CMTime(seconds: at, preferredTimescale: 90_000)).image)
    let picture = look.map { Painter($0).paint(filmed) } ?? filmed
    let scale = min(1, side / max(picture.extent.width, picture.extent.height))
    let small = picture.transformed(by: CGAffineTransform(scaleX: scale, y: scale), highQualityDownsample: true)
    let quality = [kCGImageDestinationLossyCompressionQuality as CIImageRepresentationOption: 0.8]
    guard let colours = CGColorSpace(name: CGColorSpace.sRGB),
      let jpeg = context.jpegRepresentation(of: small, colorSpace: colours, options: quality)
    else { throw PhoneError(code: "io", text: "a picture that cannot be drawn") }
    return jpeg
  }
}

extension Look.Overlay {
  func drawn(_ width: Int, _ height: Int) -> CGImage? {
    guard let colours = CGColorSpace(name: CGColorSpace.sRGB),
      let canvas = CGContext(
        data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: colours,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { return nil }
    canvas.interpolationQuality = .high
    let up = Double(height)
    let black = shade.map { CGColor(srgbRed: 0, green: 0, blue: 0, alpha: $0.alpha) }
    if let gradient = CGGradient(colorsSpace: colours, colors: black as CFArray, locations: shade.map { CGFloat($0.at) }) {
      canvas.drawLinearGradient(gradient, start: CGPoint(x: 0, y: up), end: .zero, options: [])
    }
    if let cover { cover.draw(on: canvas, upwards: up) }
    if let bar {
      canvas.setFillColor(CGColor(srgbRed: 1, green: 0.69, blue: 0, alpha: 1))
      canvas.fill(bar.upwards(in: up))
    }
    for line in lines { line.draw(on: canvas, upwards: up) }
    return canvas.makeImage()
  }
}

extension Look.Cover {
  fileprivate func draw(on canvas: CGContext, upwards height: Double) {
    let options: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: 1024,
    ]
    guard let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
      let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    else { return }
    let place = area.upwards(in: height)
    let shape = CGPath(roundedRect: place, cornerWidth: radius, cornerHeight: radius, transform: nil)
    canvas.saveGState()
    canvas.setShadow(offset: .zero, blur: 2 * radius, color: CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.4))
    canvas.setFillColor(CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 1))
    canvas.addPath(shape)
    canvas.fillPath()
    canvas.setShadow(offset: .zero, blur: 0, color: nil)
    canvas.addPath(shape)
    canvas.clip()
    // The middle of a cover that is not square.
    let (w, h) = (Double(image.width), Double(image.height))
    let scale = max(place.width / w, place.height / h)
    canvas.draw(
      image, in: CGRect(x: place.midX - w * scale / 2, y: place.midY - h * scale / 2, width: w * scale, height: h * scale))
    canvas.restoreGState()
  }
}

extension Look.Line {
  /// Core Text puts every script in its order, and finds letters and emoji
  /// that the font does not have.
  fileprivate func draw(on canvas: CGContext, upwards height: Double) {
    let wide = CTLineGetTypographicBounds(set(text, size), nil, nil, nil)
    let fitting = wide > width ? max(size * 0.75, size * width / wide) : size
    let line = set(text, fitting)
    let shown = CTLineCreateTruncatedLine(line, width, .end, set("…", fitting)) ?? line
    canvas.saveGState()
    // Letters may carry any number of marks above and below them.
    canvas.clip(to: CGRect(x: x, y: height - baseline - size, width: width, height: size * 2.5))
    canvas.textPosition = CGPoint(x: x, y: height - baseline)
    CTLineDraw(shown, canvas)
    canvas.restoreGState()
  }

  private func set(_ text: String, _ size: Double) -> CTLine {
    let kind: CTFontUIFontType = bold ? .emphasizedSystem : .system
    let white = CGColor(srgbRed: 1, green: 1, blue: 1, alpha: alpha)
    var attributes: [CFString: Any] = [kCTForegroundColorAttributeName: white]
    attributes[kCTFontAttributeName] = CTFontCreateUIFontForLanguage(kind, size, nil)
    return CTLineCreateWithAttributedString(CFAttributedStringCreate(nil, text as CFString, attributes as CFDictionary))
  }
}
