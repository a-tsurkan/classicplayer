// Draws ClassicPlayer's 1024×1024 app icon: a clapperboard (in the spirit of Media Player
// Classic's) with a play triangle, on a dark macOS-style rounded square.
//   swiftc -O draw_icon.swift -o /tmp/draw_icon && /tmp/draw_icon icon.png
// make_icons.sh turns it into the macOS .icns, the Linux .png and the Windows .ico.
import AppKit
import CoreGraphics

let size = 1024
let space = CGColorSpaceCreateDeviceRGB()
guard let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                          space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { exit(1) }
// Work in top-left coordinates.
ctx.translateBy(x: 0, y: CGFloat(size))
ctx.scaleBy(x: 1, y: -1)

func rgb(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1) -> CGColor {
    CGColor(colorSpace: space, components: [r / 255, g / 255, b / 255, a])!
}
func gradient(_ colors: [CGColor], _ locations: [CGFloat]) -> CGGradient {
    CGGradient(colorsSpace: space, colors: colors as CFArray, locations: locations)!
}
func rounded(_ r: CGRect, _ radius: CGFloat) -> CGPath {
    CGPath(roundedRect: r, cornerWidth: radius, cornerHeight: radius, transform: nil)
}
func fill(_ path: CGPath, _ g: CGGradient, from: CGPoint, to: CGPoint) {
    ctx.saveGState()
    ctx.addPath(path)
    ctx.clip()
    ctx.drawLinearGradient(g, start: from, end: to, options: [])
    ctx.restoreGState()
}

// `--full-bleed`: the background fills the whole square and the OS rounds the corners (macOS 26+
// puts icons that are not exactly its rounded square on a grey plate). Otherwise: a rounded square
// on the classic macOS grid (824 px, ~185 px corners), as Windows and Linux show the PNG as is.
let fullBleed = CommandLine.arguments.contains("--full-bleed")
let corner: CGFloat = fullBleed ? 0 : 185
let plate = fullBleed ? CGRect(x: 0, y: 0, width: 1024, height: 1024) : CGRect(x: 100, y: 100, width: 824, height: 824)
ctx.saveGState()
if !fullBleed {
    ctx.setShadow(offset: CGSize(width: 0, height: -12), blur: 28, color: rgb(0, 0, 0, 0.45))
}
ctx.addPath(rounded(plate, corner))
ctx.setFillColor(rgb(30, 34, 42))
ctx.fillPath()
ctx.restoreGState()
fill(rounded(plate, corner), gradient([rgb(64, 72, 88), rgb(22, 25, 31)], [0, 1]),
     from: CGPoint(x: 512, y: plate.minY), to: CGPoint(x: 512, y: plate.maxY))
// Soft highlight on the upper half.
fill(rounded(plate.insetBy(dx: fullBleed ? 0 : 6, dy: fullBleed ? 0 : 6), max(corner - 5, 0)), gradient([rgb(255, 255, 255, 0.10), rgb(255, 255, 255, 0)], [0, 1]),
     from: CGPoint(x: 512, y: plate.minY + 6), to: CGPoint(x: 512, y: 520))

// Full bleed: the artwork grows a little with the larger background.
if fullBleed {
    let k: CGFloat = 1.12
    ctx.translateBy(x: 512, y: 512)
    ctx.scaleBy(x: k, y: k)
    ctx.translateBy(x: -512, y: -512)
}

// Clapperboard body.
let body = CGRect(x: 214, y: 392, width: 596, height: 420)
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -10), blur: 22, color: rgb(0, 0, 0, 0.55))
ctx.addPath(rounded(body, 46))
ctx.setFillColor(rgb(16, 16, 18))
ctx.fillPath()
ctx.restoreGState()
fill(rounded(body, 46), gradient([rgb(58, 58, 62), rgb(12, 12, 14)], [0, 1]),
     from: CGPoint(x: 512, y: body.minY), to: CGPoint(x: 512, y: body.maxY))

// White screen panel.
let panel = body.insetBy(dx: 40, dy: 40).offsetBy(dx: 0, dy: 6)
fill(rounded(panel, 26), gradient([rgb(255, 255, 255), rgb(222, 226, 232)], [0, 1]),
     from: CGPoint(x: 512, y: panel.minY), to: CGPoint(x: 512, y: panel.maxY))

// Play triangle: orange like MPC's "3", with blue and green echoes of its "2" and "1".
func triangle(_ cx: CGFloat, _ cy: CGFloat, _ h: CGFloat) -> CGPath {
    let p = CGMutablePath()
    let w = h * 0.9
    p.move(to: CGPoint(x: cx - w * 0.42, y: cy - h / 2))
    p.addLine(to: CGPoint(x: cx + w * 0.58, y: cy))
    p.addLine(to: CGPoint(x: cx - w * 0.42, y: cy + h / 2))
    p.closeSubpath()
    return p
}
let cy = panel.midY
for (dx, color) in [(-62.0, rgb(40, 150, 70)), (-31.0, rgb(30, 110, 205))] {
    ctx.saveGState()
    ctx.addPath(triangle(panel.midX + CGFloat(dx) + 30, cy, 236))
    ctx.setFillColor(color)
    ctx.fillPath()
    ctx.restoreGState()
}
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -4), blur: 10, color: rgb(0, 0, 0, 0.35))
ctx.addPath(triangle(panel.midX + 30, cy, 236))
ctx.setFillColor(rgb(235, 90, 30))
ctx.fillPath()
ctx.restoreGState()
fill(triangle(panel.midX + 30, cy, 236), gradient([rgb(255, 150, 70), rgb(225, 70, 25)], [0, 1]),
     from: CGPoint(x: 0, y: cy - 118), to: CGPoint(x: 0, y: cy + 118))

// Striped clapper arm, hinged at the top-left corner and lifted.
func stripes(in rect: CGRect, angle: CGFloat, pivot: CGPoint) {
    ctx.saveGState()
    ctx.translateBy(x: pivot.x, y: pivot.y)
    ctx.rotate(by: angle)
    ctx.translateBy(x: -pivot.x, y: -pivot.y)
    ctx.setShadow(offset: CGSize(width: 0, height: -6), blur: 14, color: rgb(0, 0, 0, 0.5))
    let shape = rounded(rect, 18)
    ctx.addPath(shape)
    ctx.setFillColor(rgb(14, 14, 16))
    ctx.fillPath()
    ctx.setShadow(offset: .zero, blur: 0, color: nil)
    ctx.addPath(shape)
    ctx.clip()
    let stripe: CGFloat = 92
    var x = rect.minX - rect.height
    var white = true
    while x < rect.maxX + rect.height {
        if white {
            let p = CGMutablePath()
            p.move(to: CGPoint(x: x, y: rect.maxY))
            p.addLine(to: CGPoint(x: x + rect.height * 0.8, y: rect.minY))
            p.addLine(to: CGPoint(x: x + rect.height * 0.8 + stripe * 0.55, y: rect.minY))
            p.addLine(to: CGPoint(x: x + stripe * 0.55, y: rect.maxY))
            p.closeSubpath()
            ctx.addPath(p)
            ctx.setFillColor(rgb(245, 245, 247))
            ctx.fillPath()
        }
        white.toggle()
        x += stripe * 0.55
    }
    ctx.restoreGState()
}
// Fixed lower bar on top of the body, then the open arm above it.
stripes(in: CGRect(x: 214, y: 318, width: 596, height: 86), angle: 0, pivot: CGPoint(x: 236, y: 400))
stripes(in: CGRect(x: 214, y: 214, width: 596, height: 86), angle: -0.24, pivot: CGPoint(x: 236, y: 300))

// Hinge with three rivets (as on MPC's clapperboard).
ctx.saveGState()
ctx.addPath(rounded(CGRect(x: 196, y: 290, width: 92, height: 130), 30))
ctx.setFillColor(rgb(20, 20, 22))
ctx.fillPath()
for (x, y) in [(222.0, 322.0), (258.0, 322.0), (240.0, 382.0)] {
    let r = CGRect(x: x - 13, y: y - 13, width: 26, height: 26)
    fill(CGPath(ellipseIn: r, transform: nil), gradient([rgb(250, 250, 250), rgb(150, 150, 155)], [0, 1]),
         from: CGPoint(x: x, y: y - 13), to: CGPoint(x: x, y: y + 13))
}
ctx.restoreGState()

guard let image = ctx.makeImage() else { exit(1) }
let rep = NSBitmapImageRep(cgImage: image)
let out = CommandLine.arguments.dropFirst().first { !$0.hasPrefix("--") } ?? "icon.png"
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: out))
