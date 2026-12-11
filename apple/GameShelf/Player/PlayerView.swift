import GameShelfCore
import SwiftUI
import UIKit

/// The emulator's picture: a layer with sharp (nearest neighbour) scaling.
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

private struct GameScreen: UIViewRepresentable {
  let runner: GameRunner

  func makeUIView(context: Context) -> GameScreenView {
    let view = GameScreenView()
    runner.view = view
    return view
  }

  func updateUIView(_ view: GameScreenView, context: Context) {}
}

/// Full screen game, with touch controls when no controller is connected.
struct PlayerView: View {
  @StateObject var runner: GameRunner
  let onClose: (GameRunner) -> Void

  @ObservedObject private var controllers = Controllers.shared
  @Environment(\.scenePhase) private var scenePhase
  @State private var message: String?

  var body: some View {
    GeometryReader { geometry in
      let landscape = geometry.size.width > geometry.size.height
      ZStack {
        Color.black.ignoresSafeArea()
        if landscape {
          GameScreen(runner: runner)
            .aspectRatio(CGFloat(runner.av.aspectRatio), contentMode: .fit)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .ignoresSafeArea()
          if controllers.current == nil {
            TouchControls(runner: runner, layout: .landscape)
          }
        } else {
          VStack(spacing: 0) {
            GameScreen(runner: runner)
              .aspectRatio(CGFloat(runner.av.aspectRatio), contentMode: .fit)
              .frame(maxWidth: .infinity)
            if controllers.current == nil {
              TouchControls(runner: runner, layout: .portrait)
                .frame(maxHeight: .infinity)
            } else {
              Spacer()
            }
          }
        }
        VStack {
          HStack {
            Spacer()
            GlassIconButton(systemName: "pause.fill", size: 36) { runner.setPaused(true) }
              .padding(.trailing, 12)
              .opacity(0.7)
          }
          Spacer()
        }
        if runner.paused {
          PauseMenu(runner: runner, message: $message) { onClose(runner) }
        }
      }
    }
    .statusBarHidden(true)
    .onAppear {
      Controllers.shared.onPause = { [weak runner] in runner?.setPaused(true) }
      runner.start()
    }
    .onChange(of: scenePhase) { phase in
      if phase != .active {
        runner.flush()
        if !runner.paused { runner.setPaused(true) }
      }
    }
  }
}

/// Resume, save and load a state, reset, quit. Works with touch and controller.
private struct PauseMenu: View {
  @ObservedObject var runner: GameRunner
  @Binding var message: String?
  let onQuit: () -> Void
  @StateObject private var nav = NavLayer()

  private enum Item: String, CaseIterable {
    case resume, save, load, reset, quit
  }

  var body: some View {
    ZStack {
      Color.black.opacity(0.55).ignoresSafeArea()
      VStack(spacing: 10) {
        Text(runner.game.title).font(.headline).lineLimit(2).multilineTextAlignment(.center)
        Text(runner.emulator.displayName).font(.caption).foregroundColor(.secondary)
        if let error = runner.error {
          Text(error).font(.caption).foregroundColor(.red).multilineTextAlignment(.center)
        }
        if let message {
          Text(message).font(.caption).foregroundColor(.secondary)
        }
        VStack(spacing: 8) {
          button(.resume, "Weiterspielen", "play.fill").disabled(runner.error != nil)
          button(.save, "Spielstand sichern", "square.and.arrow.down")
          button(.load, "Spielstand laden", "square.and.arrow.up").disabled(!runner.hasState)
          button(.reset, "Neu starten", "arrow.counterclockwise")
          button(.quit, "Beenden", "xmark")
        }
        .padding(.top, 6)
        Text("Controller: Home oder Select + Start öffnet dieses Menü.")
          .font(.caption2).foregroundColor(.secondary).multilineTextAlignment(.center)
      }
      .padding(20)
      .frame(maxWidth: 300)
      .glassPanel(cornerRadius: 24)
      .padding()
    }
    .colorScheme(.dark)
    .onAppear {
      nav.setList(Item.allCases.map(\.rawValue))
      nav.focused = Item.resume.rawValue
      nav.onBack = { if runner.error == nil { runner.setPaused(false) } }
      nav.onConfirm = { id in
        if let item = Item(rawValue: id) { perform(item) }
      }
    }
    .controllerLayer(nav)
  }

  private func perform(_ item: Item) {
    switch item {
    case .resume:
      if runner.error == nil { runner.setPaused(false) }
    case .save:
      Task {
        do {
          try await runner.saveState()
          message = "Gesichert."
          SaveSync.shared.uploadState(runner)
        } catch {
          message = describe(error)
        }
      }
    case .load:
      guard runner.hasState else { return }
      Task {
        do {
          try await runner.loadState()
          runner.setPaused(false)
        } catch {
          message = describe(error)
        }
      }
    case .reset:
      runner.reset()
      runner.setPaused(false)
    case .quit:
      onQuit()
    }
  }

  private func button(_ item: Item, _ title: String, _ symbol: String) -> some View {
    Button { perform(item) } label: {
      Label(title, systemImage: symbol)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 10)
        .padding(.horizontal, 14)
        .background(Color.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
    .buttonStyle(.plain)
    .controllerFocus(item.rawValue, in: nav, cornerRadius: 12)
  }
}
