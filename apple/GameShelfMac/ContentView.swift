import GameShelfCore
import SwiftUI

enum SidebarItem: Hashable {
  case home, library
  case platform(Platform)
}

/// Sidebar with the sections and every platform, content on the right
/// (IronNote's layout). While a game runs, it fills the window.
struct ContentView: View {
  @EnvironmentObject private var app: MacAppState
  @EnvironmentObject private var servers: Servers
  @ObservedObject private var sync = SaveSync.shared
  @State private var selection: SidebarItem? = .home
  @State private var path = NavigationPath()
  @State private var query = ""
  @State private var results: [Game]?
  @State private var searching = false

  var body: some View {
    Group {
      if let runner = app.playing {
        MacPlayerView(runner: runner)
      } else {
        split
      }
    }
    .task { await app.refresh() }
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
        Button("Diesen Mac behalten") { sync.conflict?.resolve(.keepLocal) }
      },
      message: {
        if let conflict = sync.conflict {
          Text(
            "„\(conflict.game.title)“ hat auf dem Server einen anderen Spielstand (\(Formatting.relative(conflict.remote.updatedAt))). Welcher soll gelten? Der andere bleibt auf dem Server erhalten."
          )
        }
      }
    )
  }

  private var split: some View {
    NavigationSplitView {
      List(selection: $selection) {
        Section {
          Label("Jetzt spielen", systemImage: "play.circle").tag(SidebarItem.home)
          Label("Bibliothek", systemImage: "square.stack").tag(SidebarItem.library)
        }
        if !app.allPlatforms.isEmpty {
          Section("Plattformen") {
            ForEach(app.allPlatforms, id: \.id) { platform in
              HStack {
                Label(platform.name, systemImage: symbol(for: platform))
                Spacer()
                Text("\(platform.gameCount)")
                  .font(.callout.monospacedDigit())
                  .foregroundStyle(Theme.tertiary)
              }
              .tag(SidebarItem.platform(platform))
            }
          }
        }
      }
      .navigationSplitViewColumnWidth(min: 200, ideal: 230)
      .safeAreaInset(edge: .bottom) { StatusFooter() }
    } detail: {
      NavigationStack(path: $path) {
        Group {
          if let results {
            SearchResultsView(query: query, games: results, searching: searching)
          } else {
            switch selection ?? .home {
            case .home: MacHomeView()
            case .library: MacLibraryView()
            case .platform(let platform): MacPlatformView(platform: platform)
            }
          }
        }
        .navigationDestination(for: Game.self) { game in
          MacGameDetailView(game: game)
        }
      }
    }
    .searchable(text: $query, placement: .sidebar, prompt: "Spiele suchen")
    .onSubmit(of: .search) { Task { await search() } }
    .onChange(of: query) { _, value in
      if value.isEmpty { results = nil }
    }
    .onChange(of: selection) { _, _ in
      path = NavigationPath()
      results = nil
      query = ""
    }
    .toolbar {
      ToolbarItem {
        Button {
          Task { await app.refresh() }
        } label: {
          Label("Aktualisieren", systemImage: "arrow.clockwise")
        }
        .disabled(app.loading)
      }
    }
  }

  private func search() async {
    let text = query.trimmingCharacters(in: .whitespaces)
    guard !text.isEmpty else { return }
    path = NavigationPath()
    searching = true
    results = []
    defer { searching = false }
    var found: [Game] = []
    for server in servers.servers {
      guard let client = servers.client(for: server.id) else { continue }
      if let games = try? await offMain({ try client.search(query: text) }) { found += games }
    }
    if text == query.trimmingCharacters(in: .whitespaces) { results = found }
  }

  private func symbol(for platform: Platform) -> String {
    let slug = platform.slug.lowercased()
    if ["gb", "gbc", "gba", "nds", "psp", "gamegear", "ngp", "ngpc", "wonderswan", "lynx", "pokemini"].contains(where: slug.hasPrefix) {
      return "iphone.gen1"
    }
    if slug.contains("arcade") || slug == "neogeoaes" || slug == "mame" { return "arcade.stick" }
    return "gamecontroller"
  }
}

/// Bottom of the sidebar: what is happening right now.
private struct StatusFooter: View {
  @EnvironmentObject private var app: MacAppState
  @ObservedObject private var downloads = Downloads.shared

  var body: some View {
    let progress = downloads.progress.values.first
    if app.preparing != nil || app.loading || app.status != nil || progress != nil {
      VStack(alignment: .leading, spacing: 4) {
        if let progress {
          ProgressView(value: progress)
        } else {
          ProgressView().controlSize(.small)
        }
        Text(app.status ?? (app.loading ? "Lade Bibliothek …" : app.preparing?.title ?? ""))
          .font(.caption)
          .foregroundStyle(Theme.secondary)
          .lineLimit(1)
      }
      .padding(12)
      .frame(maxWidth: .infinity, alignment: .leading)
    }
  }
}
