import GameShelfCore
import SwiftUI

@main
struct GameShelfApp: App {
  @StateObject private var app = AppState.shared
  @StateObject private var servers = Servers.shared

  init() {
    #if DEBUG
      DebugSetup.run()
    #endif
    _ = Controllers.shared
  }

  var body: some Scene {
    WindowGroup {
      RootView()
        .environmentObject(app)
        .environmentObject(servers)
    }
  }
}

/// App-wide presentation state and the "play" flow.
@MainActor
final class AppState: ObservableObject {
  static let shared = AppState()

  @Published var detail: Game?
  @Published var playing: GameRunner?
  @Published var message: String?
  @Published var preparing: Game?

  /// Download if needed, sync the save, start the emulator.
  func play(_ game: Game, with choice: EmulatorChoice? = nil) {
    guard preparing == nil, playing == nil else { return }
    guard let emulator = choice ?? Emulators.shared.preferred(for: game) else {
      message =
        game.multiFile
        ? "Spiele aus mehreren Dateien kann GameShelf noch nicht starten."
        : "Für \(game.platformName) ist kein Emulator installiert. Cores fügst du mit apple/import-cores.sh hinzu."
      return
    }
    preparing = game
    Task {
      defer { preparing = nil }
      do {
        if !Library.shared.isDownloaded(game) {
          try await Downloads.shared.download(game)
        }
        await SaveSync.shared.beforePlay(game, emulator: emulator)
        let path = Library.shared.store?.romPath(game: game) ?? ""
        let runner = try GameRunner(game: game, emulator: emulator, romPath: path)
        Library.shared.markPlayed(game, seconds: 0)
        detail = nil
        playing = runner
      } catch {
        message = describe(error)
      }
    }
  }

  func close(_ runner: GameRunner) {
    runner.stop()
    Library.shared.markPlayed(runner.game, seconds: runner.playedSeconds)
    playing = nil
    let game = runner.game, emulator = runner.emulator
    Task { await SaveSync.shared.afterPlay(game, emulator: emulator) }
  }
}

struct RootView: View {
  @EnvironmentObject private var app: AppState
  @ObservedObject private var sync = SaveSync.shared
  @State private var tab = 0
  private let tabCount = 4

  var body: some View {
    tabs
      .fullScreenCover(item: Binding(get: { app.playing.map(PlayingItem.init) }, set: { if $0 == nil { app.playing = nil } })) { item in
        PlayerView(runner: item.runner) { app.close($0) }
      }
      .sheet(item: $app.detail) { game in
        GameDetailSheet(game: game).environmentObject(app)
      }
      .overlay(alignment: .bottom) {
        if let game = app.preparing {
          PreparingBanner(game: game).padding(.bottom, 60)
        }
      }
      .alert(
        "Hinweis",
        isPresented: Binding(get: { app.message != nil }, set: { if !$0 { app.message = nil } }),
        actions: { Button("OK") {} },
        message: { Text(app.message ?? "") }
      )
      .alert(
        "Zwei Spielstände",
        isPresented: Binding(get: { sync.conflict != nil }, set: { _ in }),
        actions: {
          Button("Spielstand vom Server") { sync.conflict?.resolve(.useServer) }
          Button("Spielstand auf diesem Gerät") { sync.conflict?.resolve(.keepLocal) }
        },
        message: {
          if let conflict = sync.conflict {
            Text("„\(conflict.game.title)“ hat auf dem Server einen anderen Spielstand (\(Formatting.relative(conflict.remote.updatedAt))). Welcher soll gelten? Der andere bleibt auf dem Server erhalten.")
          }
        }
      )
      .onReceive(Controllers.shared.tabSteps) { step in
        tab = (tab + step + tabCount) % tabCount
      }
  }

  private var tabs: some View {
    TabView(selection: $tab) {
      HomeView()
        .tabItem { Label("Jetzt spielen", systemImage: "gamecontroller") }
        .tag(0)
      LibraryView()
        .tabItem { Label("Bibliothek", systemImage: "square.stack") }
        .tag(1)
      PlatformsView()
        .tabItem { Label("Plattformen", systemImage: "square.grid.2x2") }
        .tag(2)
      SearchView()
        .tabItem { Label("Suche", systemImage: "magnifyingglass") }
        .tag(3)
    }
  }
}

private struct PlayingItem: Identifiable {
  let runner: GameRunner
  var id: ObjectIdentifier { ObjectIdentifier(runner) }
}

private struct PreparingBanner: View {
  let game: Game
  @ObservedObject private var downloads = Downloads.shared

  var body: some View {
    HStack(spacing: 10) {
      if let progress = downloads.progress[game.id] {
        ProgressView(value: progress).frame(width: 60)
        Text("Lade \(game.title) …").lineLimit(1)
      } else {
        ProgressView()
        Text("Starte \(game.title) …").lineLimit(1)
      }
    }
    .font(.footnote.weight(.semibold))
    .padding(.horizontal, 16)
    .padding(.vertical, 10)
    .glassCapsule()
  }
}
