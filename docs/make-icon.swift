import AppKit
// GameShelf icon: violet gradient (RomM's colour family), white gamepad with a
// D-pad and two buttons, in the style of BookShelf's icon. Drawn in a 100x100 unit grid.
let size = 1024
let k = CGFloat(size) / 100
let cs = CGColorSpaceCreateDeviceRGB()
let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0, space: cs, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
let colors = [CGColor(red: 0.55, green: 0.42, blue: 0.95, alpha: 1), CGColor(red: 0.33, green: 0.20, blue: 0.70, alpha: 1)] as CFArray
let gradient = CGGradient(colorsSpace: cs, colors: colors, locations: [0, 1])!
ctx.drawLinearGradient(gradient, start: CGPoint(x: 0, y: CGFloat(size)), end: CGPoint(x: 0, y: 0), options: [])
ctx.translateBy(x: 0, y: CGFloat(size)); ctx.scaleBy(x: k, y: -k)
// Gamepad body.
let body = CGMutablePath()
body.addRoundedRect(in: CGRect(x: 16, y: 34, width: 68, height: 34), cornerWidth: 17, cornerHeight: 17)
body.addEllipse(in: CGRect(x: 14, y: 42, width: 26, height: 30))
body.addEllipse(in: CGRect(x: 60, y: 42, width: 26, height: 30))
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: 1.2), blur: 3, color: CGColor(gray: 0, alpha: 0.2))
ctx.setFillColor(CGColor(gray: 1, alpha: 1))
ctx.addPath(body); ctx.fillPath()
ctx.restoreGState()
// D-pad and buttons.
let accent = CGColor(red: 0.33, green: 0.20, blue: 0.70, alpha: 1)
ctx.setFillColor(accent)
ctx.fill(CGRect(x: 25, y: 48.5, width: 15, height: 5))
ctx.fill(CGRect(x: 30, y: 43.5, width: 5, height: 15))
ctx.setFillColor(CGColor(red: 0.95, green: 0.42, blue: 0.12, alpha: 1))
ctx.fillEllipse(in: CGRect(x: 66, y: 44, width: 7, height: 7))
ctx.fillEllipse(in: CGRect(x: 59, y: 51, width: 7, height: 7))
var image = ctx.makeImage()!
// `make-icon.swift out.png mac`: the macOS shape. The full-bleed square
// shrinks to Apple's 824 pt grid on a 1024 canvas, with rounded corners and a
// soft shadow, so it sits with the other icons in the Dock.
if CommandLine.arguments.count > 2 && CommandLine.arguments[2] == "mac" {
  let mac = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0, space: cs, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
  let inner: CGFloat = 824
  let rect = CGRect(x: (CGFloat(size) - inner) / 2, y: (CGFloat(size) - inner) / 2 + 10, width: inner, height: inner)
  let shape = CGPath(roundedRect: rect, cornerWidth: 185, cornerHeight: 185, transform: nil)
  mac.saveGState()
  mac.setShadow(offset: CGSize(width: 0, height: -10), blur: 24, color: CGColor(gray: 0, alpha: 0.35))
  mac.addPath(shape); mac.setFillColor(CGColor(gray: 0, alpha: 1)); mac.fillPath()
  mac.restoreGState()
  mac.addPath(shape); mac.clip()
  mac.draw(image, in: rect)
  image = mac.makeImage()!
}
let rep = NSBitmapImageRep(cgImage: image)
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
