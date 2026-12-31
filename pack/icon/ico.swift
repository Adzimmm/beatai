// Makes the Windows icon out of one large picture: swift ico.swift big.png BeatAI.ico
import AppKit

let big = NSBitmapImageRep(data: try! Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1])))!.cgImage!
let n = 1024
let srgb = CGColorSpace(name: CGColorSpace.sRGB)!
let bits = CGImageAlphaInfo.premultipliedLast.rawValue
var src = [UInt8](repeating: 0, count: n * n * 4)
CGContext(data: &src, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4, space: srgb, bitmapInfo: bits)!.draw(big, in: CGRect(x: 0, y: 0, width: n, height: n))

/// The picture at another size: each new pixel is the mean of what it covers. Straight RGBA, top row first.
func small(_ z: Int) -> [UInt8] {
    var out = [UInt8](repeating: 0, count: z * z * 4)
    let k = Double(n) / Double(z)
    func parts(_ i: Int) -> [(Int, Double)] {
        let (a, b) = (Double(i) * k, Double(i + 1) * k)
        return (Int(a)..<min(n, Int(b.rounded(.up)))).map { ($0, min(b, Double($0 + 1)) - max(a, Double($0))) }
    }
    let spans = (0..<z).map(parts)
    for y in 0..<z {
        for x in 0..<z {
            var s = [0.0, 0.0, 0.0, 0.0]
            for (j, h) in spans[y] { for (i, w) in spans[x] { for c in 0..<4 { s[c] += Double(src[(j * n + i) * 4 + c]) * w * h } } }
            let o = (y * z + x) * 4
            for c in 0..<3 { out[o + c] = s[3] > 0 ? UInt8(min(255, (s[c] / s[3] * 255).rounded())) : 0 }
            out[o + 3] = UInt8((s[3] / (k * k)).rounded())
        }
    }
    return out
}
func le<T: FixedWidthInteger>(_ v: T) -> Data { withUnsafeBytes(of: v.littleEndian) { Data($0) } }

var heads = Data(), bodies = Data()
let sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
for z in sizes {
    let px = small(z)
    var body = Data()
    if z >= 128 { // large ones are kept as PNG, which Windows reads since Vista
        let r = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: z, pixelsHigh: z, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bitmapFormat: .alphaNonpremultiplied, bytesPerRow: z * 4, bitsPerPixel: 32)!
        for i in 0..<px.count { r.bitmapData![i] = px[i] }
        body = r.representation(using: .png, properties: [:])!
    } else {
        body += le(UInt32(40)) + le(Int32(z)) + le(Int32(z * 2)) + le(UInt16(1)) + le(UInt16(32)) + Data(count: 24)
        for y in (0..<z).reversed() { for x in 0..<z { let o = (y * z + x) * 4; body += Data([px[o + 2], px[o + 1], px[o], px[o + 3]]) } }
        body += Data(count: (z + 31) / 32 * 4 * z) // the old mask; the picture has its own transparency
    }
    heads += Data([UInt8(z & 255), UInt8(z & 255), 0, 0]) + le(UInt16(1)) + le(UInt16(32)) + le(UInt32(body.count)) + le(UInt32(6 + 16 * sizes.count + bodies.count))
    bodies += body
}
try! (le(UInt16(0)) + le(UInt16(1)) + le(UInt16(sizes.count)) + heads + bodies).write(to: URL(fileURLWithPath: CommandLine.arguments[2]))
