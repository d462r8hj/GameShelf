import GameShelfCore
import SwiftUI

/// The running game, filling the window (⌃⌘F for full screen). Controller and
/// keyboard go straight to the emulator; the toolbar and the "Spiel" menu hold
/// pause, states and quit.
struct MacPlayerView: View {
  @EnvironmentObject private var app: MacAppState
  @ObservedObject var runner: GameRunner

  var body: some View {
    ZStack {
      Color.black
      GameScreen(runner: runner)
      if runner.paused {
        PauseOverlay(runner: runner)
      }
      if let status = app.status {
        VStack {
          Spacer()
          Text(status)
            .font(.callout)
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .background(.regularMaterial, in: Capsule())
            .padding(.bottom, 24)
        }
      }
    }
    .ignoresSafeArea()
    .navigationTitle(runner.game.title)
    .navigationSubtitle(runner.emulator.displayName)
    .toolbar {
      ToolbarItemGroup {
        Button {
          app.togglePause()
        } label: {
          Label(runner.paused ? "Fortsetzen" : "Pause", systemImage: runner.paused ? "play.fill" : "pause.fill")
        }
        Button {
          app.saveState()
        } label: {
          Label("Zustand speichern", systemImage: "square.and.arrow.down")
        }
        Button {
          app.loadState()
        } label: {
          Label("Zustand laden", systemImage: "clock.arrow.circlepath")
        }
        .disabled(!runner.hasState)
        Button {
          app.stop()
        } label: {
          Label("Beenden", systemImage: "xmark.circle")
        }
      }
    }
    .onAppear {
      runner.start()
      Controllers.shared.onPause = { [weak app] in app?.togglePause() }
    }
    .onDisappear { Controllers.shared.onPause = nil }
    .onReceive(NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)) { _ in
      runner.flush()
      if !runner.paused { runner.setPaused(true) }
    }
  }
}

private struct PauseOverlay: View {
  @EnvironmentObject private var app: MacAppState
  @ObservedObject var runner: GameRunner

  var body: some View {
    VStack(spacing: 14) {
      Text("Pause").font(.title2.weight(.semibold))
      if let error = runner.error {
        Text(error).font(.callout).foregroundStyle(Theme.warning).multilineTextAlignment(.center)
      }
      HStack(spacing: 10) {
        Button("Fortsetzen") { app.togglePause() }
          .buttonStyle(.borderedProminent)
          .keyboardShortcut(.defaultAction)
        Button("Neu starten") {
          runner.reset()
          app.togglePause()
        }
        Button("Beenden") { app.stop() }
      }
      .controlSize(.large)
    }
    .padding(24)
    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
  }
}

private struct GameScreen: NSViewRepresentable {
  let runner: GameRunner

  func makeNSView(context: Context) -> GameScreenView {
    let view = GameScreenView()
    runner.view = view
    return view
  }

  func updateNSView(_ view: GameScreenView, context: Context) {}
}
