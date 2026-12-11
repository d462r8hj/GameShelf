import GameController

/// A hardware keyboard as a joypad (Mac, iPad with keyboard): arrows, X = A,
/// Z = B, S = X, A = Y, Q / W = L / R, Return = Start, Right Shift = Select.
enum KeyboardInput {
  private static let map: [(GCKeyCode, PadButtons)] = [
    (.upArrow, .up), (.downArrow, .down), (.leftArrow, .left), (.rightArrow, .right),
    (.keyX, .a), (.keyZ, .b), (.keyS, .x), (.keyA, .y),
    (.keyQ, .l), (.keyW, .r), (.returnOrEnter, .start), (.rightShift, .select),
  ]

  static func buttons() -> PadButtons {
    guard let keyboard = GCKeyboard.coalesced?.keyboardInput else { return [] }
    var result: PadButtons = []
    for (code, button) in map where keyboard.button(forKeyCode: code)?.isPressed == true {
      result.insert(button)
    }
    return result
  }
}
