import GameShelfCore
import SwiftUI

/// Search across all servers.
struct SearchView: View {
  @EnvironmentObject private var app: AppState
  @EnvironmentObject private var servers: Servers
  @State private var query = ""
  @State private var results: [Game] = []
  @State private var searching = false
  @State private var error: String?
  @StateObject private var nav = NavLayer()

  var body: some View {
    NavigationView {
      List {
        ForEach(results) { game in
          Button {
            app.detail = game
          } label: {
            HStack(spacing: 12) {
              GameCover(game: game, width: 44, cornerRadius: 5)
              VStack(alignment: .leading, spacing: 2) {
                Text(game.title).font(.body).foregroundColor(.primary).lineLimit(2)
                Text(game.platformName).font(.caption).foregroundColor(.secondary)
              }
              Spacer()
              if Emulators.shared.isPlayable(game) {
                Image(systemName: "play.circle").foregroundColor(.accentColor)
              }
            }
          }
          .controllerFocus(game.id, in: nav, cornerRadius: 8)
        }
        if searching {
          HStack { Spacer(); ProgressView(); Spacer() }
        } else if let error {
          Text(error).font(.footnote).foregroundColor(.secondary)
        } else if results.isEmpty && !query.isEmpty {
          Text("Keine Treffer").foregroundColor(.secondary)
        }
      }
      .listStyle(.plain)
      .searchable(text: $query, prompt: "Spiele suchen")
      .onSubmit(of: .search) { Task { await search() } }
      .task(id: query) {
        try? await Task.sleep(nanoseconds: 400_000_000)
        await search()
      }
      .navigationTitle("Suche")
    }
    .navigationViewStyle(.stack)
    .controllerLayer(nav)
  }

  private func search() async {
    let text = query.trimmingCharacters(in: .whitespaces)
    guard text.count >= 2 else {
      results = []
      return
    }
    searching = true
    defer { searching = false }
    var found: [Game] = []
    var failure: String?
    for server in servers.servers {
      guard let client = servers.client(for: server.id) else { continue }
      do {
        found += try await offMain { try client.search(query: text) }
      } catch {
        failure = describe(error)
      }
    }
    guard text == query.trimmingCharacters(in: .whitespaces) else { return }
    results = found
    error = found.isEmpty ? failure : nil
    nav.setList(found.map(\.id))
    nav.onConfirm = { id in app.detail = found.first { $0.id == id } }
  }
}
