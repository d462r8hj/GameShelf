#if DEBUG
  import Foundation
  import GameShelfCore

  /// Launch arguments for simulator and device tests (Debug builds only):
  /// `-addServer "Name|http://host:8080|user|password"`.
  enum DebugSetup {
    @MainActor static func run() {
      let args = ProcessInfo.processInfo.arguments
      guard let index = args.firstIndex(of: "-addServer"), index + 1 < args.count else { return }
      let parts = args[index + 1].split(separator: "|", omittingEmptySubsequences: false).map(String.init)
      guard parts.count == 4 else { return }
      let servers = Servers.shared
      guard !servers.servers.contains(where: { $0.url == parts[1] }) else { return }
      let server = ServerConfig(id: servers.newID(), kind: .romm, name: parts[0], url: normalizeServerUrl(input: parts[1]), user: parts[2])
      Task { try? await servers.save(server, secret: parts[3]) }
    }
  }
#endif
