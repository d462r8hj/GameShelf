import AppKit
import SwiftUI

/// Colours and spacing shared with the other native apps (GiroCrab/DESIGN.md,
/// like IronNote): slate text in three steps, one accent, flat main columns
/// on system surfaces, numbers with tabular digits.
enum Theme {
  static let text = Color(light: "#0F172A", dark: "#F1F5F9")
  static let secondary = Color(light: "#4B5A70", dark: "#A3B1C4")
  static let tertiary = Color(light: "#64748B", dark: "#8494AA")
  static let positive = Color(light: "#047857", dark: "#34D399")
  static let warning = Color(light: "#B45309", dark: "#F59E0B")
  static let surface = Color(nsColor: .controlBackgroundColor)
  static let separator = Color(nsColor: .separatorColor)
}

enum Layout {
  static let inset: CGFloat = 24
  static let block: CGFloat = 14
  static let cover: CGFloat = 148
}

extension View {
  /// A section title in the main column (DESIGN.md: title3).
  func sectionTitle() -> some View {
    font(.title3.weight(.semibold)).foregroundStyle(Theme.text)
  }
}

extension Color {
  init(hex: String) {
    var s = hex
    if s.hasPrefix("#") { s.removeFirst() }
    var v: UInt64 = 0
    Scanner(string: s).scanHexInt64(&v)
    self.init(red: Double((v >> 16) & 0xFF) / 255, green: Double((v >> 8) & 0xFF) / 255, blue: Double(v & 0xFF) / 255)
  }

  /// Light/dark pair that follows the system appearance.
  init(light: String, dark: String) {
    let l = NSColor(Color(hex: light)), d = NSColor(Color(hex: dark))
    self.init(nsColor: NSColor(name: nil) { $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? d : l })
  }
}
