#!/usr/bin/env swift
import AppKit
import CoreGraphics
import Foundation

// Generates the official Pliw Hop icon (macOS .icns + PNGs for Tauri v2)
// following the Pliw App Unified Icon Design Standard (84% squircle + "P." badge).
let args = CommandLine.arguments
let iconsDir = args.count > 1 ? args[1] : "src-tauri/icons"
let previewPngPath = args.count > 2 ? args[2] : nil

func renderIcon(size: Int) -> Data? {
    let s = CGFloat(size)
    let colorSpace = CGColorSpaceCreateDeviceRGB()
    guard let ctx = CGContext(
        data: nil,
        width: size,
        height: size,
        bitsPerComponent: 8,
        bytesPerRow: 0,
        space: colorSpace,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    ) else { return nil }

    ctx.interpolationQuality = .high
    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)

    // 1. Standard macOS squircle (84% of canvas, centered) with soft drop shadow
    let innerSize = s * 0.84
    let inset = (s - innerSize) * 0.5
    let cardRect = CGRect(x: inset, y: inset, width: innerSize, height: innerSize)
    let cardRadius = innerSize * 0.225
    let cardPath = CGPath(roundedRect: cardRect, cornerWidth: cardRadius, cornerHeight: cardRadius, transform: nil)

    ctx.saveGState()
    ctx.setShadow(
        offset: CGSize(width: 0, height: -s * 0.014),
        blur: s * 0.028,
        color: CGColor(red: 0, green: 0, blue: 0, alpha: 0.22)
    )
    ctx.addPath(cardPath)
    ctx.setFillColor(CGColor(red: 0.88, green: 0.24, blue: 0.34, alpha: 1.0))
    ctx.fillPath()
    ctx.restoreGState()

    // 2. Pliw Hop signature gradient: Luminous Coral-Amber -> Electric Rose -> Deep Crimson
    ctx.saveGState()
    ctx.addPath(cardPath)
    ctx.clip()

    let bgColors = [
        CGColor(red: 1.00, green: 0.55, blue: 0.30, alpha: 1.0), // #FF8C4C luminous coral-amber top-left
        CGColor(red: 0.96, green: 0.25, blue: 0.37, alpha: 1.0), // #F43F5E electric rose-coral center
        CGColor(red: 0.62, green: 0.07, blue: 0.22, alpha: 1.0)  // #9F1239 deep crimson bottom-right
    ] as CFArray
    if let bgGrad = CGGradient(colorsSpace: colorSpace, colors: bgColors, locations: [0.0, 0.52, 1.0]) {
        ctx.drawLinearGradient(
            bgGrad,
            start: CGPoint(x: cardRect.minX, y: cardRect.maxY),
            end: CGPoint(x: cardRect.maxX, y: cardRect.minY),
            options: []
        )
    }

    // Soft top-left specular radial glow
    let glowColors = [
        CGColor(red: 1.0, green: 0.92, blue: 0.78, alpha: 0.40),
        CGColor(red: 1.0, green: 0.92, blue: 0.78, alpha: 0.0)
    ] as CFArray
    if let glow = CGGradient(colorsSpace: colorSpace, colors: glowColors, locations: [0.0, 1.0]) {
        ctx.drawRadialGradient(
            glow,
            startCenter: CGPoint(x: cardRect.minX + innerSize * 0.22, y: cardRect.maxY - innerSize * 0.16),
            startRadius: 0,
            endCenter: CGPoint(x: cardRect.minX + innerSize * 0.22, y: cardRect.maxY - innerSize * 0.16),
            endRadius: innerSize * 0.68,
            options: []
        )
    }
    ctx.restoreGState()

    // Subtle inner rim highlight on squircle
    ctx.saveGState()
    let rimPath = CGPath(
        roundedRect: cardRect.insetBy(dx: s * 0.005, dy: s * 0.005),
        cornerWidth: cardRadius * 0.98,
        cornerHeight: cardRadius * 0.98,
        transform: nil
    )
    ctx.addPath(rimPath)
    ctx.setStrokeColor(CGColor(red: 1, green: 1, blue: 1, alpha: 0.24))
    ctx.setLineWidth(max(1.0, s * 0.008))
    ctx.strokePath()
    ctx.restoreGState()

    // 3. Centerpiece: Dual Frosted-Glass Screens + Hopping Cursor Arc
    // Shifted slightly up-left to keep generous breathing room from the bottom-right "P." badge
    let screenW = innerSize * 0.34
    let screenH = innerSize * 0.42
    let gap = innerSize * 0.075
    let totalW = screenW * 2 + gap
    let startX = cardRect.midX - totalW * 0.5 - innerSize * 0.015
    let centerY = cardRect.midY + innerSize * 0.03

    let leftScreen = CGRect(x: startX, y: centerY - screenH * 0.5, width: screenW, height: screenH)
    let rightScreen = CGRect(x: startX + screenW + gap, y: centerY - screenH * 0.5, width: screenW, height: screenH)
    let screenR = innerSize * 0.085

    func drawGlassScreen(_ rect: CGRect, topAlpha: CGFloat, botAlpha: CGFloat, strokeAlpha: CGFloat, shadowAlpha: CGFloat) {
        let p = CGPath(roundedRect: rect, cornerWidth: screenR, cornerHeight: screenR, transform: nil)
        ctx.saveGState()
        ctx.setShadow(
            offset: CGSize(width: 0, height: -s * 0.016),
            blur: s * 0.032,
            color: CGColor(red: 0.25, green: 0.02, blue: 0.08, alpha: shadowAlpha)
        )
        ctx.addPath(p)
        ctx.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: topAlpha * 0.45))
        ctx.fillPath()
        ctx.restoreGState()

        ctx.saveGState()
        ctx.addPath(p)
        ctx.clip()
        let cols = [
            CGColor(red: 1.0, green: 1.0, blue: 1.0, alpha: topAlpha),
            CGColor(red: 1.0, green: 0.92, blue: 0.94, alpha: botAlpha)
        ] as CFArray
        if let g = CGGradient(colorsSpace: colorSpace, colors: cols, locations: [0.0, 1.0]) {
            ctx.drawLinearGradient(
                g,
                start: CGPoint(x: rect.midX, y: rect.maxY),
                end: CGPoint(x: rect.midX, y: rect.minY),
                options: []
            )
        }
        ctx.restoreGState()

        ctx.saveGState()
        ctx.addPath(p)
        ctx.setStrokeColor(CGColor(red: 1, green: 1, blue: 1, alpha: strokeAlpha))
        ctx.setLineWidth(max(1.0, s * 0.008))
        ctx.strokePath()
        ctx.restoreGState()
    }

    // Left screen (translucent frosted glass) & Right screen (brighter destination screen)
    drawGlassScreen(leftScreen, topAlpha: 0.52, botAlpha: 0.34, strokeAlpha: 0.60, shadowAlpha: 0.20)
    drawGlassScreen(rightScreen, topAlpha: 0.96, botAlpha: 0.84, strokeAlpha: 0.95, shadowAlpha: 0.30)

    // Hopping curved trail arc jumping from left screen across gap to right screen
    let hopStart = CGPoint(x: leftScreen.midX - screenW * 0.08, y: leftScreen.midY - screenH * 0.05)
    let hopPeak = CGPoint(x: (leftScreen.maxX + rightScreen.minX) * 0.5, y: leftScreen.maxY + innerSize * 0.14)
    let hopEnd = CGPoint(x: rightScreen.midX - screenW * 0.08, y: rightScreen.midY + screenH * 0.08)

    ctx.saveGState()
    ctx.setShadow(
        offset: CGSize(width: 0, height: -s * 0.012),
        blur: s * 0.024,
        color: CGColor(red: 0.28, green: 0.02, blue: 0.08, alpha: 0.34)
    )
    let arcPath = CGMutablePath()
    arcPath.move(to: hopStart)
    arcPath.addQuadCurve(to: hopEnd, control: hopPeak)
    ctx.addPath(arcPath)
    ctx.setStrokeColor(CGColor(red: 1, green: 1, blue: 1, alpha: 0.96))
    ctx.setLineWidth(max(2.0, innerSize * 0.044))
    ctx.setLineCap(.round)
    ctx.strokePath()
    ctx.restoreGState()

    // Origin dot on left screen
    let dotR = innerSize * 0.036
    ctx.saveGState()
    ctx.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 0.96))
    ctx.fillEllipse(in: CGRect(x: hopStart.x - dotR, y: hopStart.y - dotR, width: dotR * 2, height: dotR * 2))
    ctx.restoreGState()

    // Crisp pointer cursor landing on right screen (tinted with coral-crimson so it pops on white glass)
    let cScale = innerSize * 0.20
    let cx = rightScreen.midX - cScale * 0.18
    let cy = rightScreen.midY + cScale * 0.42
    let cursorPath = CGMutablePath()
    cursorPath.move(to: CGPoint(x: cx, y: cy))
    cursorPath.addLine(to: CGPoint(x: cx, y: cy - cScale * 0.96))
    cursorPath.addLine(to: CGPoint(x: cx + cScale * 0.28, y: cy - cScale * 0.70))
    cursorPath.addLine(to: CGPoint(x: cx + cScale * 0.46, y: cy - cScale * 1.02))
    cursorPath.addLine(to: CGPoint(x: cx + cScale * 0.62, y: cy - cScale * 0.92))
    cursorPath.addLine(to: CGPoint(x: cx + cScale * 0.44, y: cy - cScale * 0.60))
    cursorPath.addLine(to: CGPoint(x: cx + cScale * 0.78, y: cy - cScale * 0.58))
    cursorPath.closeSubpath()

    ctx.saveGState()
    ctx.setShadow(
        offset: CGSize(width: 0, height: -s * 0.010),
        blur: s * 0.020,
        color: CGColor(red: 0.35, green: 0.04, blue: 0.12, alpha: 0.28)
    )
    ctx.addPath(cursorPath)
    ctx.setFillColor(CGColor(red: 0.82, green: 0.14, blue: 0.28, alpha: 1.0))
    ctx.fillPath()
    ctx.addPath(cursorPath)
    ctx.setStrokeColor(CGColor(red: 1, green: 1, blue: 1, alpha: 0.95))
    ctx.setLineWidth(max(1.0, s * 0.010))
    ctx.setLineJoin(.round)
    ctx.strokePath()
    ctx.restoreGState()

    // 4. Mandatory Unified Pliw App ("P." Orbit L·i + PW) bottom-right corner badge
    let badgeSize = s * 0.26
    let badgeInset = s * 0.05
    let badgeRect = CGRect(
        x: s - badgeInset - badgeSize,
        y: badgeInset,
        width: badgeSize,
        height: badgeSize
    )
    let badgeCorner = badgeSize * 0.25
    let borderW = max(2.0, badgeSize * 0.065)

    // White cutout ring + soft shadow
    ctx.saveGState()
    let ringRect = badgeRect.insetBy(dx: -borderW * 0.5, dy: -borderW * 0.5)
    let ringPath = CGPath(
        roundedRect: ringRect,
        cornerWidth: badgeCorner + borderW * 0.35,
        cornerHeight: badgeCorner + borderW * 0.35,
        transform: nil
    )
    ctx.setShadow(
        offset: CGSize(width: 0, height: -badgeSize * 0.045),
        blur: badgeSize * 0.12,
        color: CGColor(red: 0, green: 0, blue: 0, alpha: 0.42)
    )
    ctx.addPath(ringPath)
    ctx.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 0.96))
    ctx.fillPath()
    ctx.restoreGState()

    // Dark charcoal squircle fill
    ctx.saveGState()
    let badgePath = CGPath(roundedRect: badgeRect, cornerWidth: badgeCorner, cornerHeight: badgeCorner, transform: nil)
    ctx.addPath(badgePath)
    ctx.clip()
    let badgeGradCols = [
        CGColor(red: 0x2c / 255.0, green: 0x2c / 255.0, blue: 0x2e / 255.0, alpha: 1.0),
        CGColor(red: 0x14 / 255.0, green: 0x14 / 255.0, blue: 0x16 / 255.0, alpha: 1.0)
    ] as CFArray
    if let bg = CGGradient(colorsSpace: colorSpace, colors: badgeGradCols, locations: [0.0, 1.0]) {
        ctx.drawLinearGradient(
            bg,
            start: CGPoint(x: badgeRect.midX, y: badgeRect.maxY),
            end: CGPoint(x: badgeRect.midX, y: badgeRect.minY),
            options: []
        )
    }
    ctx.restoreGState()

    // Subtle inner rim on badge
    ctx.saveGState()
    let bRim = CGPath(
        roundedRect: badgeRect.insetBy(dx: badgeSize * 0.015, dy: badgeSize * 0.015),
        cornerWidth: badgeCorner * 0.94,
        cornerHeight: badgeCorner * 0.94,
        transform: nil
    )
    ctx.addPath(bRim)
    ctx.setStrokeColor(CGColor(red: 1, green: 1, blue: 1, alpha: 0.16))
    ctx.setLineWidth(max(1.0, badgeSize * 0.02))
    ctx.strokePath()
    ctx.restoreGState()

    // Geometric "Orbit L·i" (PW + L·i) monogram inside badge
    func mapPt(_ svgX: CGFloat, _ svgY: CGFloat) -> CGPoint {
        CGPoint(
            x: badgeRect.minX + (svgX / 64.0) * badgeSize,
            y: badgeRect.minY + (1.0 - svgY / 64.0) * badgeSize
        )
    }
    ctx.saveGState()
    let accentColor = CGColor(red: 0xa1 / 255.0, green: 0xa1 / 255.0, blue: 0xa6 / 255.0, alpha: 1.0)
    let primaryColor = CGColor(red: 0xf5 / 255.0, green: 0xf5 / 255.0, blue: 0xf7 / 255.0, alpha: 1.0)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)

    if size >= 32 {
        let center = mapPt(32.0, 32.0)
        let orbitR = badgeSize * (21.5 / 64.0)
        ctx.setStrokeColor(accentColor)
        ctx.setFillColor(accentColor)
        ctx.setLineWidth(max(1.0, badgeSize * (3.0 / 64.0)))
        ctx.beginPath()
        ctx.addArc(center: center, radius: orbitR, startAngle: 138 * .pi / 180, endAngle: -56 * .pi / 180, clockwise: false)
        ctx.strokePath()
        ctx.beginPath()
        ctx.addArc(center: center, radius: orbitR, startAngle: 22 * .pi / 180, endAngle: -34 * .pi / 180, clockwise: true)
        ctx.strokePath()
        let dotC = mapPt(47.2, 16.8)
        let dotR = badgeSize * (2.3 / 64.0)
        ctx.fillEllipse(in: CGRect(x: dotC.x - dotR, y: dotC.y - dotR, width: dotR * 2, height: dotR * 2))
    }

    let pPath = CGMutablePath()
    pPath.move(to: mapPt(18.6, 41.1))
    pPath.addLine(to: mapPt(22.4, 22.9))
    pPath.addLine(to: mapPt(28.8, 22.9))
    pPath.addCurve(to: mapPt(33.6, 28.2), control1: mapPt(32.3, 22.9), control2: mapPt(34.3, 25.0))
    pPath.addCurve(to: mapPt(26.8, 33.4), control1: mapPt(33.0, 31.5), control2: mapPt(30.3, 33.4))
    pPath.addLine(to: mapPt(22.9, 33.4))

    let wPath = CGMutablePath()
    wPath.move(to: mapPt(31.2, 22.9))
    wPath.addLine(to: mapPt(34.1, 41.1))
    wPath.addLine(to: mapPt(39.0, 29.1))
    wPath.addLine(to: mapPt(42.4, 41.1))
    wPath.addLine(to: mapPt(46.7, 22.9))

    ctx.setStrokeColor(primaryColor)
    ctx.setLineWidth(max(1.2, badgeSize * (3.9 / 64.0)))
    ctx.addPath(pPath)
    ctx.strokePath()
    ctx.addPath(wPath)
    ctx.strokePath()
    ctx.restoreGState()

    guard let cgImg = ctx.makeImage() else { return nil }
    let rep = NSBitmapImageRep(cgImage: cgImg)
    return rep.representation(using: .png, properties: [:])
}

let iconsURL = URL(fileURLWithPath: iconsDir)
try FileManager.default.createDirectory(at: iconsURL, withIntermediateDirectories: true)

let tmpIconset = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("PliwHop.iconset")
try? FileManager.default.removeItem(at: tmpIconset)
try FileManager.default.createDirectory(at: tmpIconset, withIntermediateDirectories: true)

let specs: [(String, Int)] = [
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024)
]

for (name, px) in specs {
    if let png = renderIcon(size: px) {
        try png.write(to: tmpIconset.appendingPathComponent(name))
        if px == 32 && name == "icon_32x32.png" {
            try png.write(to: iconsURL.appendingPathComponent("32x32.png"))
        } else if px == 128 && name == "icon_128x128.png" {
            try png.write(to: iconsURL.appendingPathComponent("128x128.png"))
        } else if px == 256 && name == "icon_128x128@2x.png" {
            try png.write(to: iconsURL.appendingPathComponent("128x128@2x.png"))
        } else if px == 1024 {
            try png.write(to: iconsURL.appendingPathComponent("icon.png"))
        } else if px == 512 && name == "icon_512x512.png", let previewPngPath = previewPngPath {
            try png.write(to: URL(fileURLWithPath: previewPngPath))
        }
    }
}

let icnsURL = iconsURL.appendingPathComponent("icon.icns")
let proc = Process()
proc.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
proc.arguments = ["-c", "icns", tmpIconset.path, "-o", icnsURL.path]
try proc.run()
proc.waitUntilExit()
try? FileManager.default.removeItem(at: tmpIconset)

if proc.terminationStatus == 0 {
    print("Generated icons in \(iconsURL.path)")
} else {
    fputs("iconutil failed with status \(proc.terminationStatus)\n", stderr)
    exit(1)
}
