import SwiftUI
import UIKit

/// On-screen gamepad: D-pad, face buttons, Select and Start. Multi-touch, and a
/// finger may slide from one button to the next (as on Delta or RetroArch).
struct TouchControls: UIViewRepresentable {
  enum Layout { case portrait, landscape }

  let runner: GameRunner
  let layout: Layout

  func makeUIView(context: Context) -> TouchPadView {
    let view = TouchPadView(faces: TouchPadView.faces(for: runner.game.platformSlug), layout: layout)
    view.onChange = { [weak runner] buttons in runner?.touchButtons = buttons }
    return view
  }

  func updateUIView(_ view: TouchPadView, context: Context) {
    view.layout = layout
  }
}

final class TouchPadView: UIView {
  struct Control {
    let label: String
    let buttons: PadButtons
    var frame: CGRect = .zero
    let round: Bool
  }

  var onChange: (PadButtons) -> Void = { _ in }
  var layout: TouchControls.Layout {
    didSet { if oldValue != layout { setNeedsLayout() } }
  }

  private let faces: [PadButtons]
  private var controls: [Control] = []
  private var dpad: CGRect = .zero
  private var touches: [UITouch: PadButtons] = [:]
  private var layers: [CAShapeLayer] = []
  private var labels: [CATextLayer] = []

  static func faces(for slug: String) -> [PadButtons] {
    switch slug.lowercased() {
    case "snes", "sfam": return [.a, .b, .x, .y, .l, .r]
    case "gba": return [.a, .b, .l, .r]
    case "genesis-slash-megadrive", "genesis", "megadrive", "segacd", "sega-cd", "sega32": return [.a, .b, .y]
    default: return [.a, .b]
    }
  }

  init(faces: [PadButtons], layout: TouchControls.Layout) {
    self.faces = faces
    self.layout = layout
    super.init(frame: .zero)
    isMultipleTouchEnabled = true
    backgroundColor = .clear
  }

  required init?(coder: NSCoder) { fatalError() }

  override func layoutSubviews() {
    super.layoutSubviews()
    let b = bounds.inset(by: safeAreaInsets)
    let size = min(b.width, b.height)
    let landscape = layout == .landscape
    let padSize = landscape ? min(150, size * 0.42) : min(150, b.width * 0.42)
    let button = padSize * 0.36
    let centerY = landscape ? b.maxY - padSize * 0.75 : b.midY - 10
    dpad = CGRect(x: b.minX + 16, y: centerY - padSize / 2, width: padSize, height: padSize)

    controls = []
    let faceCenter = CGPoint(x: b.maxX - 16 - padSize / 2, y: centerY)
    let positions: [PadButtons: CGPoint] = [
      .a: CGPoint(x: faceCenter.x + button * 0.75, y: faceCenter.y),
      .b: CGPoint(x: faceCenter.x, y: faceCenter.y + button * 0.75),
      .x: CGPoint(x: faceCenter.x, y: faceCenter.y - button * 0.75),
      .y: CGPoint(x: faceCenter.x - button * 0.75, y: faceCenter.y),
    ]
    let names: [PadButtons: String] = [.a: "A", .b: "B", .x: "X", .y: "Y"]
    for face in faces {
      guard let center = positions[face], let name = names[face] else { continue }
      let label = faces == [.a, .b, .y] ? (face == .y ? "A" : face == .b ? "B" : "C") : name
      controls.append(
        Control(
          label: label, buttons: face,
          frame: CGRect(x: center.x - button / 2, y: center.y - button / 2, width: button, height: button), round: true))
    }
    if faces.contains(.l) {
      let top = landscape ? b.minY + 50 : dpad.minY - 50
      controls.append(Control(label: "L", buttons: .l, frame: CGRect(x: b.minX + 16, y: top, width: 70, height: 32), round: false))
      controls.append(Control(label: "R", buttons: .r, frame: CGRect(x: b.maxX - 86, y: top, width: 70, height: 32), round: false))
    }
    let smallY = landscape ? b.maxY - 34 : b.maxY - 40
    controls.append(Control(label: "SELECT", buttons: .select, frame: CGRect(x: b.midX - 82, y: smallY, width: 74, height: 26), round: false))
    controls.append(Control(label: "START", buttons: .start, frame: CGRect(x: b.midX + 8, y: smallY, width: 74, height: 26), round: false))
    redraw()
  }

  private func redraw() {
    (layers + labels).forEach { $0.removeFromSuperlayer() }
    layers = []
    labels = []
    let fill = UIColor.white.withAlphaComponent(layout == .landscape ? 0.18 : 0.12).cgColor
    // D-pad as a cross.
    let third = dpad.width / 3
    let cross = UIBezierPath()
    cross.append(UIBezierPath(roundedRect: dpad.insetBy(dx: third, dy: 0), cornerRadius: 6))
    cross.append(UIBezierPath(roundedRect: dpad.insetBy(dx: 0, dy: third), cornerRadius: 6))
    addShape(cross.cgPath, fill: fill)
    for control in controls {
      let path =
        control.round
        ? UIBezierPath(ovalIn: control.frame) : UIBezierPath(roundedRect: control.frame, cornerRadius: control.frame.height / 2)
      addShape(path.cgPath, fill: fill)
      let text = CATextLayer()
      text.string = control.label
      text.fontSize = control.round ? 18 : 11
      text.font = UIFont.systemFont(ofSize: 12, weight: .bold)
      text.foregroundColor = UIColor.white.withAlphaComponent(0.8).cgColor
      text.alignmentMode = .center
      text.contentsScale = UIScreen.main.scale
      let height = text.fontSize + 4
      text.frame = CGRect(x: control.frame.minX, y: control.frame.midY - height / 2, width: control.frame.width, height: height)
      layer.addSublayer(text)
      labels.append(text)
    }
  }

  private func addShape(_ path: CGPath, fill: CGColor) {
    let shape = CAShapeLayer()
    shape.path = path
    shape.fillColor = fill
    layer.addSublayer(shape)
    layers.append(shape)
  }

  private func buttons(at point: CGPoint) -> PadButtons {
    let hit = dpad.insetBy(dx: -20, dy: -20)
    if hit.contains(point) {
      let dx = point.x - dpad.midX, dy = point.y - dpad.midY
      let dead = dpad.width * 0.12
      var result: PadButtons = []
      if dx < -dead { result.insert(.left) }
      if dx > dead { result.insert(.right) }
      if dy < -dead { result.insert(.up) }
      if dy > dead { result.insert(.down) }
      // Diagonals only near the corners.
      if result.contains(.left) || result.contains(.right), result.contains(.up) || result.contains(.down) {
        if abs(abs(dx) - abs(dy)) > dpad.width * 0.18 {
          result = abs(dx) > abs(dy) ? result.intersection([.left, .right]) : result.intersection([.up, .down])
        }
      }
      return result
    }
    for control in controls where control.frame.insetBy(dx: -8, dy: -8).contains(point) {
      return control.buttons
    }
    return []
  }

  private func update() {
    let held = touches.values.reduce(PadButtons()) { $0.union($1) }
    onChange(held)
  }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
    for touch in touches { self.touches[touch] = buttons(at: touch.location(in: self)) }
    update()
  }

  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
    for touch in touches { self.touches[touch] = buttons(at: touch.location(in: self)) }
    update()
  }

  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
    for touch in touches { self.touches[touch] = nil }
    update()
  }

  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
    touchesEnded(touches, with: event)
  }
}
