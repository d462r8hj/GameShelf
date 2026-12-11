import Foundation
import GameShelfCore

/// The configured servers and one Rust `ServerClient` per server.
@MainActor
final class Servers: ObservableObject {
  static let shared = Servers()

  @Published private(set) var servers: [ServerConfig] = []
  private let store: ServerStore?
  private var clients: [String: ServerClient] = [:]

  private init() {
    store = try? ServerStore(dataDir: Paths.data.path)
    servers = store?.servers() ?? []
  }

  func secret(for id: String) -> String { Keychain.read("secret-\(id)") ?? "" }

  func client(for id: String) -> ServerClient? {
    if let client = clients[id] { return client }
    guard let server = servers.first(where: { $0.id == id }) else { return nil }
    let client = ServerClient(server: server, secret: secret(for: id), transport: URLSessionTransport.shared)
    clients[id] = client
    return client
  }

  func server(_ id: String) -> ServerConfig? { servers.first { $0.id == id } }

  func newID() -> String { store?.newId() ?? UUID().uuidString }

  /// Checks the connection, then stores the server and its secret.
  func save(_ server: ServerConfig, secret: String) async throws {
    let client = ServerClient(server: server, secret: secret, transport: URLSessionTransport.shared)
    try await offMain { try client.validate() }
    Keychain.write(secret, account: "secret-\(server.id)")
    try store?.save(server: server)
    clients[server.id] = client
    servers = store?.servers() ?? []
  }

  func remove(_ server: ServerConfig) {
    try? store?.remove(id: server.id)
    try? Library.shared.store?.removeServer(serverId: server.id)
    Keychain.write(nil, account: "secret-\(server.id)")
    clients[server.id] = nil
    servers = store?.servers() ?? []
    Library.shared.reload()
  }

  /// Auth headers for an address on one of the servers (covers, badges).
  func headers(for url: URL) -> [String: String] {
    guard let server = servers.first(where: { url.absoluteString.hasPrefix($0.url) }),
      let client = client(for: server.id)
    else { return [:] }
    return Dictionary(client.authHeaders().map { ($0.name, $0.value) }, uniquingKeysWith: { a, _ in a })
  }
}

/// The games played or downloaded on this device (Rust `GameLibrary`).
@MainActor
final class Library: ObservableObject {
  static let shared = Library()

  let store: GameLibrary?
  @Published private(set) var entries: [LibraryEntry] = []

  private init() {
    store = try? GameLibrary(dataDir: Paths.data.path)
    reload()
  }

  func reload() {
    entries = store?.entries() ?? []
  }

  func entry(_ id: String) -> LibraryEntry? { entries.first { $0.game.id == id } }

  var continuePlaying: [LibraryEntry] {
    let ids = Servers.shared.servers.map(\.id)
    return entries.filter { $0.lastPlayed > 0 && ids.contains($0.game.serverId) }
  }

  func isDownloaded(_ game: Game) -> Bool { store?.isDownloaded(game: game) ?? false }

  func add(_ game: Game) {
    try? store?.add(game: game)
    reload()
  }

  func markPlayed(_ game: Game, seconds: UInt64) {
    try? store?.markPlayed(game: game, seconds: seconds)
    reload()
  }

  func remove(_ game: Game) {
    try? store?.remove(id: game.id)
    reload()
  }

  func removeDownload(_ game: Game) {
    try? store?.removeDownload(game: game)
    objectWillChange.send()
  }
}
