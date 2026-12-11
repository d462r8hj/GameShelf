import Foundation
import GameShelfCore

/// Battery saves and save states with the server, like Audiobookshelf's
/// progress sync: pull before a game starts, push after it ends. The rules
/// (who wins, when to ask) live in the Rust core (`planSaveSync`).
@MainActor
final class SaveSync: ObservableObject {
  static let shared = SaveSync()

  enum Resolution { case useServer, keepLocal }

  /// Set while the user has to decide between two saves.
  @Published var conflict: (game: Game, remote: RemoteSave, resolve: (Resolution) -> Void)?
  @Published var lastError: String?

  /// Before playing: fetch the server's save when it is newer. Offline is fine.
  func beforePlay(_ game: Game, emulator: EmulatorChoice) async {
    guard let library = Library.shared.store, let client = Servers.shared.client(for: game.serverId) else { return }
    let path = library.savePath(game: game, emulator: emulator.tag)
    guard let detail = try? await offMain({ try client.detail(game: game) }) else { return }
    let record = library.entry(id: game.id)?.saveSync
    let action = planSaveSync(localHash: saveFileHash(path: path), remote: detail.saves, emulator: emulator.tag, record: record)
    switch action {
    case .upToDate:
      break
    case .download(let remote):
      await download(remote, to: path, game: game)
    case .upload(let replace):
      await upload(game, emulator: emulator, path: path, replace: replace)
    case .conflict(let remote):
      let choice = await ask(game, remote)
      switch choice {
      case .useServer:
        await download(remote, to: path, game: game)
      case .keepLocal:
        await upload(game, emulator: emulator, path: path, replace: remote.emulator == emulator.tag ? remote.id : nil)
      }
    }
  }

  /// After playing: upload the save when it changed.
  func afterPlay(_ game: Game, emulator: EmulatorChoice) async {
    guard let library = Library.shared.store, let client = Servers.shared.client(for: game.serverId) else { return }
    let path = library.savePath(game: game, emulator: emulator.tag)
    guard saveFileHash(path: path) != nil else { return }
    let record = library.entry(id: game.id)?.saveSync
    let remote = (try? await offMain({ try client.detail(game: game) }))?.saves
    guard let remote else {
      lastError = "Spielstand nicht hochgeladen: Server nicht erreichbar. Beim nächsten Start erneut."
      return
    }
    switch planSaveSync(localHash: saveFileHash(path: path), remote: remote, emulator: emulator.tag, record: record) {
    case .upload(let replace):
      await upload(game, emulator: emulator, path: path, replace: replace)
    case .conflict:
      // The server's save changed while we played: keep both, never overwrite.
      await upload(game, emulator: emulator, path: path, replace: nil)
    case .upToDate, .download:
      break
    }
  }

  /// Uploads the quick-save state, replacing the last one uploaded for this game.
  func uploadState(_ runner: GameRunner) {
    let game = runner.game, emulator = runner.emulator.tag, path = runner.statePath
    guard let client = Servers.shared.client(for: game.serverId) else { return }
    let key = "state.\(game.id).\(emulator)"
    let previous = UserDefaults.standard.string(forKey: key)
    Task {
      do {
        let save = try await offMain {
          try client.uploadSave(game: game, kind: .state, path: path, emulator: emulator, replace: previous)
        }
        UserDefaults.standard.set(save.id, forKey: key)
      } catch {
        // A replaced state may have been deleted on the server: upload as new.
        if previous != nil,
          let save = try? await offMain({
            try client.uploadSave(game: game, kind: .state, path: path, emulator: emulator, replace: nil)
          })
        {
          UserDefaults.standard.set(save.id, forKey: key)
        }
      }
    }
  }

  private func ask(_ game: Game, _ remote: RemoteSave) async -> Resolution {
    await withCheckedContinuation { continuation in
      conflict = (game, remote, { [weak self] choice in
        self?.conflict = nil
        continuation.resume(returning: choice)
      })
    }
  }

  private func download(_ remote: RemoteSave, to path: String, game: Game) async {
    guard let client = Servers.shared.client(for: game.serverId) else { return }
    do {
      let hash = try await offMain { try client.downloadSave(save: remote, path: path) }
      try Library.shared.store?.setSyncRecord(
        id: game.id, record: SyncRecord(remoteId: remote.id, remoteUpdatedAt: remote.updatedAt, localHash: hash))
    } catch {
      lastError = "Spielstand nicht geladen: \(describe(error))"
    }
  }

  private func upload(_ game: Game, emulator: EmulatorChoice, path: String, replace: String?) async {
    guard let client = Servers.shared.client(for: game.serverId) else { return }
    Library.shared.add(game)
    do {
      let saved = try await offMain {
        try client.uploadSave(game: game, kind: .save, path: path, emulator: emulator.tag, replace: replace)
      }
      try Library.shared.store?.setSyncRecord(
        id: game.id,
        record: SyncRecord(remoteId: saved.id, remoteUpdatedAt: saved.updatedAt, localHash: saveFileHash(path: path) ?? ""))
    } catch {
      lastError = "Spielstand nicht hochgeladen: \(describe(error))"
    }
  }
}
