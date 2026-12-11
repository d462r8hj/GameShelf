import AppKit
import GameShelfCore
import SwiftUI

/// macOS app: native SwiftUI on the shared Rust core, like IronNote's Mac app.
/// Library, details, save sync and emulation are the iOS app's code.
@main
struct GameShelfMacApp: App {
  @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
  @StateObject private var app = MacAppState.shared
  @StateObject private var servers = Servers.shared
  @StateObject private var emulators = Emulators.shared

  init() {
    _ = Controllers.shared
  }

  var body: some Scene {
    WindowGroup("GameShelf") {
      ContentView()
        .environmentObject(app)
        .environmentObject(servers)
        .environmentObject(emulators)
        .frame(minWidth: 860, minHeight: 560)
    }
    .defaultSize(width: 1180, height: 780)
    .commands {
      CommandGroup(replacing: .newItem) {}
      CommandMenu("Spiel") {
        Button(app.playing?.paused == true ? "Fortsetzen" : "Pause") { app.togglePause() }
          .keyboardShortcut("p", modifiers: .command)
          .disabled(app.playing == nil)
        Button("Zustand speichern") { app.saveState() }
          .keyboardShortcut("s", modifiers: .command)
          .disabled(app.playing == nil)
        Button("Zustand laden") { app.loadState() }
          .keyboardShortcut("l", modifiers: .command)
          .disabled(app.playing == nil)
        Button("Neu starten") { app.playing?.reset() }
          .keyboardShortcut("r", modifiers: [.command, .shift])
          .disabled(app.playing == nil)
        Divider()
        Button("Spiel beenden") { app.stop() }
          .keyboardShortcut(.escape, modifiers: .command)
          .disabled(app.playing == nil)
      }
      CommandGroup(after: .toolbar) {
        Button("Bibliothek aktualisieren") { Task { await app.refresh() } }
          .keyboardShortcut("r", modifiers: .command)
      }
    }

    Settings {
      MacSettingsView()
        .environmentObject(servers)
        .environmentObject(emulators)
        .environmentObject(app)
    }
  }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
  func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

  func applicationWillTerminate(_ notification: Notification) {
    MainActor.assumeIsolated { MacAppState.shared.stop() }
  }
}

/// Server data shown in the window, and the play flow.
@MainActor
final class MacAppState: ObservableObject {
  static let shared = MacAppState()

  @Published var shelves: [String: [Shelf]] = [:]
  @Published var platforms: [String: [Platform]] = [:]
  @Published var users: [String: UserInfo] = [:]
  @Published var playing: GameRunner?
  @Published var preparing: Game?
  @Published var status: String?
  @Published var message: String?
  @Published var loading = false

  var allPlatforms: [Platform] {
    platforms.values.flatMap { $0 }.filter { $0.gameCount > 0 }
      .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
  }

  func refresh() async {
    loading = true
    defer { loading = false }
    for server in Servers.shared.servers {
      guard let client = Servers.shared.client(for: server.id) else { continue }
      do {
        async let shelves = offMain { try client.homeShelves() }
        async let platforms = offMain { try client.platforms() }
        self.shelves[server.id] = try await shelves
        self.platforms[server.id] = try await platforms
        users[server.id] = try? await offMain { try client.user() }
      } catch {
        message = "\(server.name): \(describe(error))"
      }
    }
  }

  /// Download what is missing (game, core), pull the save, start the emulator.
  func play(_ game: Game, with choice: EmulatorChoice? = nil) {
    guard preparing == nil, playing == nil else { return }
    preparing = game
    Task {
      defer { preparing = nil; status = nil }
      do {
        var emulator = choice ?? Emulators.shared.preferred(for: game)
        if emulator == nil, let core = Emulators.shared.suggestedDownload(for: game) {
          status = "Lade \(core.displayName) …"
          try await Emulators.shared.download(core.name)
          emulator = Emulators.shared.preferred(for: game)
        }
        guard let emulator else {
          message =
            game.multiFile
            ? "Spiele aus mehreren Dateien kann GameShelf noch nicht starten."
            : "Für \(game.platformName) gibt es noch keinen Emulator."
          return
        }
        if !Library.shared.isDownloaded(game) {
          status = "Lade \(game.title) …"
          try await Downloads.shared.download(game)
        }
        status = "Gleiche Spielstand ab …"
        await SaveSync.shared.beforePlay(game, emulator: emulator)
        let path = Library.shared.store?.romPath(game: game) ?? ""
        let runner = try GameRunner(game: game, emulator: emulator, romPath: path)
        Library.shared.markPlayed(game, seconds: 0)
        playing = runner
      } catch {
        message = describe(error)
      }
    }
  }

  func stop() {
    guard let runner = playing else { return }
    runner.stop()
    Library.shared.markPlayed(runner.game, seconds: runner.playedSeconds)
    playing = nil
    let game = runner.game, emulator = runner.emulator
    Task { await SaveSync.shared.afterPlay(game, emulator: emulator) }
  }

  func togglePause() {
    guard let runner = playing else { return }
    runner.setPaused(!runner.paused)
  }

  func saveState() {
    guard let runner = playing else { return }
    Task {
      do {
        try await runner.saveState()
        SaveSync.shared.uploadState(runner)
        status = "Zustand gespeichert"
        try? await Task.sleep(nanoseconds: 1_500_000_000)
        status = nil
      } catch {
        message = describe(error)
      }
    }
  }

  func loadState() {
    guard let runner = playing, runner.hasState else { return }
    Task {
      do { try await runner.loadState() } catch { message = describe(error) }
    }
  }
}
