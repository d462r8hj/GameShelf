import Combine
import GameController
import SwiftUI

/// Libretro joypad bits (bit n = button id n), shared with the Rust core.
struct PadButtons: OptionSet, Hashable {
  let rawValue: UInt32
  static let b = PadButtons(rawValue: 1 << 0)
  static let y = PadButtons(rawValue: 1 << 1)
  static let select = PadButtons(rawValue: 1 << 2)
  static let start = PadButtons(rawValue: 1 << 3)
  static let up = PadButtons(rawValue: 1 << 4)
  static let down = PadButtons(rawValue: 1 << 5)
  static let left = PadButtons(rawValue: 1 << 6)
  static let right = PadButtons(rawValue: 1 << 7)
  static let a = PadButtons(rawValue: 1 << 8)
  static let x = PadButtons(rawValue: 1 << 9)
  static let l = PadButtons(rawValue: 1 << 10)
  static let r = PadButtons(rawValue: 1 << 11)
  static let l2 = PadButtons(rawValue: 1 << 12)
  static let r2 = PadButtons(rawValue: 1 << 13)
  static let l3 = PadButtons(rawValue: 1 << 14)
  static let r3 = PadButtons(rawValue: 1 << 15)
}

enum NavEvent {
  case up, down, left, right, confirm, back, previousTab, nextTab, options
}

/// Bluetooth (and MFi / USB) controllers: menu navigation outside games,
/// the joypad state inside them.
@MainActor
final class Controllers: ObservableObject {
  static let shared = Controllers()

  @Published private(set) var current: GCController?
  /// While a game runs, events go to the game instead of the menus.
  var inGame = false
  /// Called in a game when the player asks for the pause menu (Home, or Select + Start).
  var onPause: (() -> Void)?
  /// Tab switching with the shoulder buttons (RootView listens).
  let tabSteps = PassthroughSubject<Int, Never>()

  private var layers: [NavLayer] = []
  private var repeatTimer: Timer?
  private var heldDirection: NavEvent?

  var name: String? { current?.vendorName }

  private init() {
    GCController.shouldMonitorBackgroundEvents = false
    NotificationCenter.default.addObserver(forName: .GCControllerDidConnect, object: nil, queue: .main) { [weak self] note in
      let controller = note.object as? GCController
      MainActor.assumeIsolated { self?.attach(controller) }
    }
    NotificationCenter.default.addObserver(forName: .GCControllerDidDisconnect, object: nil, queue: .main) { [weak self] _ in
      MainActor.assumeIsolated { self?.attach(GCController.controllers().first) }
    }
    attach(GCController.controllers().first)
    GCController.startWirelessControllerDiscovery {}
  }

  // MARK: Game input

  /// The buttons held right now, polled once per emulated frame.
  func buttons() -> PadButtons {
    guard let pad = current?.extendedGamepad else {
      return microButtons()
    }
    var held: PadButtons = []
    let stick = pad.leftThumbstick
    if pad.dpad.up.isPressed || stick.yAxis.value > 0.5 { held.insert(.up) }
    if pad.dpad.down.isPressed || stick.yAxis.value < -0.5 { held.insert(.down) }
    if pad.dpad.left.isPressed || stick.xAxis.value < -0.5 { held.insert(.left) }
    if pad.dpad.right.isPressed || stick.xAxis.value > 0.5 { held.insert(.right) }
    // RetroArch layout: the bottom face button is B, the right one A.
    if pad.buttonA.isPressed { held.insert(.b) }
    if pad.buttonB.isPressed { held.insert(.a) }
    if pad.buttonX.isPressed { held.insert(.y) }
    if pad.buttonY.isPressed { held.insert(.x) }
    if pad.leftShoulder.isPressed { held.insert(.l) }
    if pad.rightShoulder.isPressed { held.insert(.r) }
    if pad.leftTrigger.isPressed { held.insert(.l2) }
    if pad.rightTrigger.isPressed { held.insert(.r2) }
    if pad.leftThumbstickButton?.isPressed == true { held.insert(.l3) }
    if pad.rightThumbstickButton?.isPressed == true { held.insert(.r3) }
    if pad.buttonOptions?.isPressed == true { held.insert(.select) }
    if pad.buttonMenu.isPressed { held.insert(.start) }
    return held
  }

  private func microButtons() -> PadButtons {
    guard let pad = current?.microGamepad else { return [] }
    var held: PadButtons = []
    if pad.dpad.up.isPressed { held.insert(.up) }
    if pad.dpad.down.isPressed { held.insert(.down) }
    if pad.dpad.left.isPressed { held.insert(.left) }
    if pad.dpad.right.isPressed { held.insert(.right) }
    if pad.buttonA.isPressed { held.insert(.b) }
    if pad.buttonX.isPressed { held.insert(.a) }
    if pad.buttonMenu.isPressed { held.insert(.start) }
    return held
  }

  // MARK: Menu navigation

  func push(_ layer: NavLayer) {
    layers.removeAll { $0 === layer }
    layers.append(layer)
  }

  func remove(_ layer: NavLayer) {
    layers.removeAll { $0 === layer }
  }

  private func attach(_ controller: GCController?) {
    current = controller
    guard let controller else { return }
    if let pad = controller.extendedGamepad {
      pad.dpad.valueChangedHandler = { [weak self] _, x, y in
        MainActor.assumeIsolated { self?.direction(x: x, y: y) }
      }
      pad.leftThumbstick.valueChangedHandler = { [weak self] _, x, y in
        MainActor.assumeIsolated { self?.direction(x: x, y: y) }
      }
      pad.buttonA.pressedChangedHandler = { [weak self] _, _, pressed in
        if pressed { MainActor.assumeIsolated { self?.send(.confirm) } }
      }
      pad.buttonB.pressedChangedHandler = { [weak self] _, _, pressed in
        if pressed { MainActor.assumeIsolated { self?.send(.back) } }
      }
      pad.leftShoulder.pressedChangedHandler = { [weak self] _, _, pressed in
        if pressed { MainActor.assumeIsolated { self?.send(.previousTab) } }
      }
      pad.rightShoulder.pressedChangedHandler = { [weak self] _, _, pressed in
        if pressed { MainActor.assumeIsolated { self?.send(.nextTab) } }
      }
      pad.buttonMenu.pressedChangedHandler = { [weak self] _, _, pressed in
        if pressed { MainActor.assumeIsolated { self?.menuPressed() } }
      }
      pad.buttonOptions?.pressedChangedHandler = { [weak self] _, _, pressed in
        if pressed { MainActor.assumeIsolated { self?.menuPressed() } }
      }
      pad.buttonHome?.pressedChangedHandler = { [weak self] _, _, pressed in
        if pressed { MainActor.assumeIsolated { self?.homePressed() } }
      }
    } else if let pad = controller.microGamepad {
      pad.dpad.valueChangedHandler = { [weak self] _, x, y in
        MainActor.assumeIsolated { self?.direction(x: x, y: y) }
      }
      pad.buttonA.pressedChangedHandler = { [weak self] _, _, pressed in
        if pressed { MainActor.assumeIsolated { self?.send(.confirm) } }
      }
      pad.buttonX.pressedChangedHandler = { [weak self] _, _, pressed in
        if pressed { MainActor.assumeIsolated { self?.send(.back) } }
      }
    }
  }

  private func menuPressed() {
    if inGame {
      // Select + Start together open the pause menu.
      if buttons().isSuperset(of: [.select, .start]) { onPause?() }
    } else {
      send(.options)
    }
  }

  private func homePressed() {
    if inGame { onPause?() } else { send(.options) }
  }

  private func direction(x: Float, y: Float) {
    let event: NavEvent?
    if abs(x) < 0.5 && abs(y) < 0.5 {
      event = nil
    } else if abs(y) >= abs(x) {
      event = y > 0 ? .up : .down
    } else {
      event = x > 0 ? .right : .left
    }
    guard event != heldDirection else { return }
    heldDirection = event
    repeatTimer?.invalidate()
    repeatTimer = nil
    guard let event else { return }
    send(event)
    // Held: repeat, like a TV remote.
    repeatTimer = Timer.scheduledTimer(withTimeInterval: 0.4, repeats: false) { [weak self] _ in
      MainActor.assumeIsolated {
        guard let self, self.heldDirection == event else { return }
        self.repeatTimer = Timer.scheduledTimer(withTimeInterval: 0.12, repeats: true) { [weak self] _ in
          MainActor.assumeIsolated {
            guard let self, self.heldDirection == event else { return }
            self.send(event)
          }
        }
      }
    }
  }

  private func send(_ event: NavEvent) {
    guard !inGame else { return }
    switch event {
    case .previousTab where layers.last?.handlesTabs != true:
      tabSteps.send(-1)
    case .nextTab where layers.last?.handlesTabs != true:
      tabSteps.send(1)
    default:
      layers.last?.handle(event)
    }
  }
}

/// One screen's navigable items as rows (a grid, a shelf per row, a list).
/// The topmost layer gets the controller's events.
@MainActor
final class NavLayer: ObservableObject {
  @Published var focused: String?
  var rows: [[String]] = [] {
    didSet { keepFocusValid() }
  }
  var onConfirm: (String) -> Void = { _ in }
  var onBack: (() -> Void)?
  var onOptions: (() -> Void)?
  var handlesTabs = false

  /// A grid as rows of `columns` items.
  func setGrid(_ ids: [String], columns: Int) {
    let columns = max(columns, 1)
    rows = stride(from: 0, to: ids.count, by: columns).map { Array(ids[$0..<min($0 + columns, ids.count)]) }
  }

  func setList(_ ids: [String]) {
    rows = ids.map { [$0] }
  }

  private func keepFocusValid() {
    if let focused, rows.contains(where: { $0.contains(focused) }) { return }
    // Focus appears only once the controller is used.
    if focused != nil { focused = rows.first?.first }
  }

  func handle(_ event: NavEvent) {
    guard !rows.isEmpty else {
      if event == .back { onBack?() }
      return
    }
    guard let focused, let row = rows.firstIndex(where: { $0.contains(focused) }),
      let column = rows[row].firstIndex(of: focused)
    else {
      if [.up, .down, .left, .right].contains(event) { self.focused = rows.first?.first }
      if event == .back { onBack?() }
      if event == .options { onOptions?() }
      return
    }
    switch event {
    case .up where row > 0:
      self.focused = rows[row - 1][min(column, rows[row - 1].count - 1)]
    case .down where row < rows.count - 1:
      self.focused = rows[row + 1][min(column, rows[row + 1].count - 1)]
    case .left where column > 0:
      self.focused = rows[row][column - 1]
    case .right where column < rows[row].count - 1:
      self.focused = rows[row][column + 1]
    case .confirm:
      onConfirm(focused)
    case .back:
      onBack?()
    case .options:
      onOptions?()
    default:
      break
    }
  }
}

extension View {
  /// Makes `layer` receive controller events while this view is on screen.
  func controllerLayer(_ layer: NavLayer) -> some View {
    onAppear { Controllers.shared.push(layer) }
      .onDisappear { Controllers.shared.remove(layer) }
  }

  /// Draws the controller focus ring around an item.
  func controllerFocus(_ id: String, in layer: NavLayer, cornerRadius: CGFloat = 10) -> some View {
    modifier(FocusRing(id: id, layer: layer, cornerRadius: cornerRadius))
  }
}

private struct FocusRing: ViewModifier {
  let id: String
  @ObservedObject var layer: NavLayer
  let cornerRadius: CGFloat

  func body(content: Content) -> some View {
    let focused = layer.focused == id
    content
      .scaleEffect(focused ? 1.06 : 1)
      .overlay(
        RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
          .stroke(Color.accentColor, lineWidth: focused ? 3 : 0)
          .padding(-4)
      )
      .animation(.easeOut(duration: 0.12), value: focused)
      .id(id)
  }
}

/// Scrolls to the focused item.
struct FocusScroller: ViewModifier {
  @ObservedObject var layer: NavLayer
  let proxy: ScrollViewProxy

  func body(content: Content) -> some View {
    content.onChange(of: layer.focused) { id in
      guard let id else { return }
      withAnimation(.easeOut(duration: 0.15)) { proxy.scrollTo(id, anchor: .center) }
    }
  }
}
