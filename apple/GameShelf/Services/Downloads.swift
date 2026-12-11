import Foundation
import GameShelfCore

/// Game downloads with progress. The Rust core builds the request (address and
/// auth headers); URLSession runs it so large files stream to disk.
@MainActor
final class Downloads: ObservableObject {
  static let shared = Downloads()

  @Published private(set) var progress: [String: Double] = [:]
  private var observations: [String: NSKeyValueObservation] = [:]
  private var tasks: [String: URLSessionDownloadTask] = [:]

  func isActive(_ game: Game) -> Bool { progress[game.id] != nil }

  func download(_ game: Game) async throws {
    guard let library = Library.shared.store, let client = Servers.shared.client(for: game.serverId) else {
      throw CoreError.Invalid(detail: "Server fehlt")
    }
    let core = try await offMain { try client.romRequest(game: game) }
    guard let url = URL(string: core.url) else { throw CoreError.Invalid(detail: core.url) }
    var request = URLRequest(url: url)
    request.timeoutInterval = 60
    core.headers.forEach { request.setValue($0.value, forHTTPHeaderField: $0.name) }
    let destination = URL(fileURLWithPath: library.romPath(game: game))
    progress[game.id] = 0
    defer {
      progress[game.id] = nil
      observations[game.id] = nil
      tasks[game.id] = nil
    }
    try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
      let task = URLSession.shared.downloadTask(with: request) { temp, response, error in
        if let error {
          continuation.resume(throwing: error)
          return
        }
        guard let temp, let http = response as? HTTPURLResponse else {
          continuation.resume(throwing: CoreError.Network(detail: "keine Antwort"))
          return
        }
        guard (200..<300).contains(http.statusCode) else {
          continuation.resume(throwing: http.statusCode == 401 ? CoreError.Unauthorized : CoreError.UnexpectedStatus(status: UInt16(http.statusCode)))
          return
        }
        do {
          try FileManager.default.createDirectory(at: destination.deletingLastPathComponent(), withIntermediateDirectories: true)
          try? FileManager.default.removeItem(at: destination)
          try FileManager.default.moveItem(at: temp, to: destination)
          continuation.resume()
        } catch {
          continuation.resume(throwing: error)
        }
      }
      observations[game.id] = task.progress.observe(\.fractionCompleted) { progress, _ in
        let value = progress.fractionCompleted
        DispatchQueue.main.async { [weak self] in
          if self?.progress[game.id] != nil { self?.progress[game.id] = value }
        }
      }
      tasks[game.id] = task
      task.resume()
    }
    Library.shared.add(game)
  }

  func cancel(_ game: Game) {
    tasks[game.id]?.cancel()
  }
}
