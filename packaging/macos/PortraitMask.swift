// A one-shot local filter. Input is straight RGBA8 on stdin. Output is a normalized
// top-left face rectangle (four little-endian floats) and a full-resolution alpha mask.
import Foundation
import Vision
import CoreImage
import CoreImage.CIFilterBuiltins
import Darwin

@available(macOS 14, *)
func separate(_ width: Int, _ height: Int, target: CGRect?) throws {
    let expected = width * height * 4
    let input = FileHandle.standardInput.readData(ofLength: expected + 1)
    guard input.count == width * height * 4,
          let provider = CGDataProvider(data: input as CFData),
          let cg = CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                           bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
                           bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
                           provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    else { exit(2) }
    let handler = VNImageRequestHandler(cgImage: cg)
    if CommandLine.arguments.last == "anchors" {
        let request = VNDetectFaceLandmarksRequest()
        try handler.perform([request])
        guard let faces = request.results, faces.count == 1, let marks = faces[0].landmarks else { exit(7) }
        func center(_ region: VNFaceLandmarkRegion2D?) -> CGPoint? {
            guard let points = region?.pointsInImage(imageSize: CGSize(width: width, height: height)), !points.isEmpty else { return nil }
            let sum = points.reduce(CGPoint.zero) { CGPoint(x: $0.x + $1.x, y: $0.y + $1.y) }
            return CGPoint(x: sum.x / CGFloat(points.count), y: CGFloat(height) - sum.y / CGFloat(points.count))
        }
        guard let a = center(marks.leftEye), let b = center(marks.rightEye), let mouth = center(marks.outerLips) else { exit(7) }
        let anchors = (a.x < b.x ? [a, b, mouth] : [b, a, mouth]).flatMap { [Float($0.x), Float($0.y)] }
        try FileHandle.standardOutput.write(contentsOf: anchors.withUnsafeBytes { Data($0) })
        return
    }
    let faces = VNDetectFaceRectanglesRequest()
    if CommandLine.arguments.count == 4 {
        try handler.perform([faces])
        var boxes = [Float]()
        for face in (faces.results ?? []).prefix(64) {
            let r = face.boundingBox
            boxes += [Float(r.minX), Float(1 - r.maxY), Float(r.width), Float(r.height)]
        }
        try FileHandle.standardOutput.write(contentsOf: boxes.withUnsafeBytes { Data($0) })
        return
    }
    let person = VNGeneratePersonSegmentationRequest()
    person.qualityLevel = .accurate
    person.outputPixelFormat = kCVPixelFormatType_OneComponent8
    try handler.perform([person, faces])
    guard let pixels = person.results?.first?.pixelBuffer else { exit(3) }
    let context = CIContext(options: [.cacheIntermediates: false])
    let frame = CGRect(x: 0, y: 0, width: width, height: height)
    let low = CIImage(cvPixelBuffer: pixels)
    let scaled = low.transformed(by: CGAffineTransform(scaleX: frame.width / low.extent.width, y: frame.height / low.extent.height))
    func raster(_ image: CIImage) -> [UInt8] {
        var result = [UInt8](repeating: 0, count: width * height)
        result.withUnsafeMutableBytes { ptr in
            if let base = ptr.baseAddress {
                context.render(image, toBitmap: base, rowBytes: width, bounds: frame, format: .L8, colorSpace: nil)
            }
        }
        return result
    }
    // Guide soft boundaries with the original photograph instead of interpolating
    // a low-resolution outline across high-contrast hair and clothing.
    var mask: [UInt8]
    if let target {
        let people = VNGeneratePersonInstanceMaskRequest()
        try handler.perform([people])
        guard let observation = people.results?.first else { exit(6) }
        let labels = observation.instanceMask
        let choice: Int? = {
            guard CVPixelBufferLockBaseAddress(labels, .readOnly) == kCVReturnSuccess else { return nil }
            defer { CVPixelBufferUnlockBaseAddress(labels, .readOnly) }
            guard CVPixelBufferGetPixelFormatType(labels) == kCVPixelFormatType_OneComponent8,
                  let ptr = CVPixelBufferGetBaseAddress(labels) else { return nil }
            let w = CVPixelBufferGetWidth(labels), h = CVPixelBufferGetHeight(labels)
            let stride = CVPixelBufferGetBytesPerRow(labels)
            let left = max(0, Int(target.minX * CGFloat(w)))
            let right = min(w, Int(ceil(target.maxX * CGFloat(w))))
            let top = max(0, Int(target.minY * CGFloat(h)))
            let bottom = min(h, Int(ceil(target.maxY * CGFloat(h))))
            guard left < right && top < bottom else { return nil }
            var votes = [Int](repeating: 0, count: 256)
            for y in top..<bottom {
                for x in left..<right {
                    let label = Int(ptr.load(fromByteOffset: y * stride + x, as: UInt8.self))
                    if label > 0 { votes[label] += 1 }
                }
            }
            let ranked = observation.allInstances.filter { $0 < 256 && votes[$0] > 0 }.sorted { votes[$0] > votes[$1] }
            guard let best = ranked.first, votes[best] * 10 >= (right - left) * (bottom - top) else { return nil }
            if ranked.count > 1 && votes[ranked[1]] * 2 > votes[best] { return nil }
            return best
        }()
        guard let choice else { exit(6) }
        let isolated = try observation.generateScaledMaskForImage(forInstances: IndexSet(integer: choice), from: handler)
        mask = raster(CIImage(cvPixelBuffer: isolated))
        // Instance confidence leaks into remote background pixels and can make the
        // entire canvas count towards the cutout's bounds. Keep a soft transition
        // between uncertain edges and the opaque subject.
        for i in mask.indices {
            let coverage = max(0, min(200, Int(mask[i]) - 32))
            mask[i] = UInt8((coverage * 255 + 100) / 200)
        }
    } else {
        let refine = CIFilter.edgePreserveUpsample()
        refine.inputImage = CIImage(cgImage: cg)
        refine.smallImage = low
        refine.spatialSigma = 2.0
        refine.lumaSigma = 0.12
        mask = raster(refine.outputImage ?? scaled)
    }
    guard mask.contains(where: { $0 > 128 }) else { exit(3) }
    // Recover carried objects and hair from foreground instances that overlap the person.
    let objects = VNGenerateForegroundInstanceMaskRequest()
    if target == nil, (try? handler.perform([objects])) != nil, let obs = objects.results?.first {
        let labels = obs.instanceMask
        var selected = IndexSet()
        if CVPixelBufferLockBaseAddress(labels, .readOnly) == kCVReturnSuccess {
            defer { CVPixelBufferUnlockBaseAddress(labels, .readOnly) }
            if let ptr = CVPixelBufferGetBaseAddress(labels), CVPixelBufferGetPixelFormatType(labels) == kCVPixelFormatType_OneComponent8 {
                let w = CVPixelBufferGetWidth(labels), h = CVPixelBufferGetHeight(labels)
                let stride = CVPixelBufferGetBytesPerRow(labels)
                var area = [Int](repeating: 0, count: 256), hits = area
                for y in 0..<h {
                    for x in 0..<w {
                        let label = Int(ptr.load(fromByteOffset: y * stride + x, as: UInt8.self))
                        if label == 0 { continue }
                        area[label] += 1
                        if mask[(y * height / h) * width + x * width / w] > 128 { hits[label] += 1 }
                    }
                }
                for i in 1..<256 where area[i] > 0 && hits[i] * 5 > area[i] * 2 { selected.insert(i) }
            }
        }
        if !selected.isEmpty, let refined = try? obs.generateScaledMaskForImage(forInstances: selected, from: handler) {
            let alpha = raster(CIImage(cvPixelBuffer: refined))
            for i in mask.indices { mask[i] = max(mask[i], alpha[i]) }
        }
    }
    var box = CGRect.zero
    for face in faces.results ?? [] {
        let rect = face.boundingBox
        let x = min(width - 1, max(0, Int(rect.midX * CGFloat(width))))
        let y = min(height - 1, max(0, Int((1 - rect.midY) * CGFloat(height))))
        if mask[y * width + x] > 128 && rect.width * rect.height > box.width * box.height { box = rect }
    }
    let values: [Float] = [Float(box.minX), Float(1 - box.maxY), Float(box.width), Float(box.height)]
    let header = values.withUnsafeBytes { (ptr: UnsafeRawBufferPointer) in Data(ptr) }
    try FileHandle.standardOutput.write(contentsOf: header)
    try FileHandle.standardOutput.write(contentsOf: Data(mask))
}

alarm(45)
guard ([3,7].contains(CommandLine.arguments.count) || (CommandLine.arguments.count == 4 && ["hair", "anchors"].contains(CommandLine.arguments[3]))), let w = Int(CommandLine.arguments[1]), let h = Int(CommandLine.arguments[2]),
      w > 0, h > 0, w <= 32768, h <= 32768, w * h <= 16_000_000 else { exit(2) }
if #available(macOS 14, *) {
    var target: CGRect?
    if CommandLine.arguments.count == 7 {
        let args = CommandLine.arguments.dropFirst(3).compactMap { Int($0) }
        guard args.count == 4, args[0] >= 0, args[1] >= 0, args[0] < args[2], args[1] < args[3],
              args[2] <= w, args[3] <= h else { exit(2) }
        target = CGRect(x: CGFloat(args[0])/CGFloat(w), y: CGFloat(args[1])/CGFloat(h),
                        width: CGFloat(args[2]-args[0])/CGFloat(w), height: CGFloat(args[3]-args[1])/CGFloat(h))
    }
    do { try separate(w,h,target:target) } catch { exit(4) }
} else { exit(5) }
