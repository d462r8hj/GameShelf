import QuartzCore
import SwiftUI

#if os(iOS)
  import UIKit

  /// Shows the emulator's frames as layer contents, scaled with nearest filtering.
  final class GameScreenView: UIView {
    override init(frame: CGRect) {
      super.init(frame: frame)
      backgroundColor = .black
      layer.magnificationFilter = .nearest
      layer.contentsGravity = .resizeAspect
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ image: CGImage) {
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      layer.contents = image
      CATransaction.commit()
    }
  }
#else
  import AppKit

  /// Shows the emulator's frames as layer contents, scaled with nearest filtering.
  final class GameScreenView: NSView {
    override init(frame: NSRect) {
      super.init(frame: frame)
      wantsLayer = true
      layer?.backgroundColor = NSColor.black.cgColor
      layer?.magnificationFilter = .nearest
      layer?.contentsGravity = .resizeAspect
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ image: CGImage) {
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      layer?.contents = image
      CATransaction.commit()
    }
  }
#endif
