import GameShelfCore
import SwiftUI

/// A cover with title and platform; opens the game's page.
struct GameTile: View {
  @EnvironmentObject private var app: MacAppState
  @ObservedObject private var library = Library.shared
  let game: Game
  var showPlatform = true
  @State private var hovering = false

  var body: some View {
    NavigationLink(value: game) {
      VStack(alignment: .leading, spacing: 6) {
        GameCover(game: game, width: Layout.cover, cornerRadius: 8)
          .overlay(alignment: .topTrailing) {
            if library.isDownloaded(game) {
              Image(systemName: "arrow.down.circle.fill")
                .symbolRenderingMode(.palette)
                .foregroundStyle(.white, Color.accentColor)
                .font(.title3)
                .padding(6)
            }
          }
          .scaleEffect(hovering ? 1.03 : 1)
          .animation(.easeOut(duration: 0.15), value: hovering)
        Text(game.title)
          .font(.callout.weight(.medium))
          .foregroundStyle(Theme.text)
          .lineLimit(2)
          .frame(width: Layout.cover, alignment: .leading)
        if showPlatform {
          Text(game.platformName)
            .font(.caption)
            .foregroundStyle(Theme.tertiary)
            .lineLimit(1)
        }
      }
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .onHover { hovering = $0 }
    .contextMenu {
      Button("Spielen") { app.play(game) }
      if library.isDownloaded(game) {
        Button("Download löschen") { library.removeDownload(game) }
      } else {
        Button("Laden") { Task { try? await Downloads.shared.download(game) } }
      }
    }
  }
}

/// A titled row of covers that scrolls sideways.
struct ShelfSection: View {
  let title: String
  let games: [Game]

  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      Text(title).sectionTitle().padding(.horizontal, Layout.inset)
      ScrollView(.horizontal, showsIndicators: false) {
        LazyHStack(alignment: .top, spacing: 18) {
          ForEach(games, id: \.id) { GameTile(game: $0) }
        }
        .padding(.horizontal, Layout.inset)
      }
    }
  }
}

/// Covers in a grid that fills the width.
struct GameGrid: View {
  let games: [Game]
  var showPlatform = true
  var onLast: (() -> Void)?

  var body: some View {
    LazyVGrid(columns: [GridItem(.adaptive(minimum: Layout.cover, maximum: Layout.cover + 20), spacing: 18, alignment: .top)], alignment: .leading, spacing: 22) {
      ForEach(games, id: \.id) { game in
        GameTile(game: game, showPlatform: showPlatform)
          .onAppear { if game.id == games.last?.id { onLast?() } }
      }
    }
    .padding(.horizontal, Layout.inset)
  }
}

struct MacHomeView: View {
  @EnvironmentObject private var app: MacAppState
  @EnvironmentObject private var servers: Servers
  @ObservedObject private var library = Library.shared
  @Environment(\.openSettings) private var openSettings

  var body: some View {
    Group {
      if servers.servers.isEmpty {
        ContentUnavailableView {
          Label("Willkommen bei GameShelf", systemImage: "gamecontroller")
        } description: {
          Text("Verbinde deinen RomM-Server, um Spiele, Spielstände und Erfolge auf diesen Mac zu holen.")
        } actions: {
          Button("Server hinzufügen …") { openSettings() }
            .buttonStyle(.borderedProminent)
        }
      } else {
        ScrollView {
          VStack(alignment: .leading, spacing: 28) {
            ForEach(servers.servers, id: \.id) { server in
              if let user = app.users[server.id] {
                UserSummary(server: server, user: user)
              }
            }
            let recent = library.continuePlaying.prefix(20).map(\.game)
            if !recent.isEmpty {
              ShelfSection(title: "Weiterspielen", games: Array(recent))
            }
            ForEach(servers.servers, id: \.id) { server in
              ForEach(app.shelves[server.id] ?? [], id: \.id) { shelf in
                if !shelf.games.isEmpty {
                  ShelfSection(
                    title: servers.servers.count > 1 ? "\(shelf.title) · \(server.name)" : shelf.title,
                    games: shelf.games)
                }
              }
            }
          }
          .padding(.vertical, Layout.inset)
        }
      }
    }
    .navigationTitle("Jetzt spielen")
  }
}

private struct UserSummary: View {
  let server: ServerConfig
  let user: UserInfo

  var body: some View {
    HStack(spacing: 28) {
      VStack(alignment: .leading, spacing: 2) {
        Text(user.name).font(.title2.weight(.semibold)).foregroundStyle(Theme.text)
        Text(server.name).font(.callout).foregroundStyle(Theme.tertiary)
      }
      Divider().frame(height: 36)
      Metric(value: "\(user.achievementsEarned)", label: "Erfolge")
      Metric(value: "\(user.gamesWithAchievements)", label: "Spiele mit Erfolgen")
      if let ra = user.raUser {
        Metric(value: ra, label: "RetroAchievements")
      }
      Spacer()
    }
    .padding(.horizontal, Layout.inset)
  }
}

private struct Metric: View {
  let value: String
  let label: String

  var body: some View {
    VStack(alignment: .leading, spacing: 2) {
      Text(value).font(.title3.weight(.semibold).monospacedDigit()).foregroundStyle(Theme.text)
      Text(label).font(.caption).foregroundStyle(Theme.tertiary)
    }
  }
}

struct MacLibraryView: View {
  @ObservedObject private var library = Library.shared

  var body: some View {
    Group {
      if library.entries.isEmpty {
        ContentUnavailableView(
          "Noch keine Spiele", systemImage: "square.stack",
          description: Text("Geladene und gespielte Spiele erscheinen hier."))
      } else {
        ScrollView {
          GameGrid(games: library.entries.map(\.game)).padding(.vertical, Layout.inset)
        }
      }
    }
    .navigationTitle("Bibliothek")
    .navigationSubtitle("\(library.entries.count) Spiele · \(Formatting.bytes(library.store?.downloadsSize() ?? 0)) geladen")
  }
}

struct MacPlatformView: View {
  @EnvironmentObject private var servers: Servers
  let platform: Platform
  @State private var games: [Game] = []
  @State private var total: UInt32 = 0
  @State private var loading = false
  @State private var error: String?

  var body: some View {
    ScrollView {
      if let error, games.isEmpty {
        ContentUnavailableView("Nicht geladen", systemImage: "exclamationmark.triangle", description: Text(error))
      }
      GameGrid(games: games, showPlatform: false) { Task { await load() } }
        .padding(.vertical, Layout.inset)
      if loading { ProgressView().padding() }
    }
    .navigationTitle(platform.name)
    .navigationSubtitle("\(platform.gameCount) Spiele")
    .task(id: platform.id) {
      games = []
      total = 0
      await load()
    }
  }

  private func load() async {
    guard !loading, games.isEmpty || UInt32(games.count) < total,
      let client = servers.client(for: platform.serverId)
    else { return }
    loading = true
    defer { loading = false }
    let id = platform.id, offset = UInt32(games.count)
    do {
      let page = try await offMain { try client.games(platformId: id, offset: offset) }
      guard id == platform.id else { return }
      games += page.games
      total = page.total
    } catch {
      self.error = describe(error)
    }
  }
}

struct SearchResultsView: View {
  let query: String
  let games: [Game]
  let searching: Bool

  var body: some View {
    ScrollView {
      if searching {
        ProgressView().padding(40)
      } else if games.isEmpty {
        ContentUnavailableView.search(text: query)
      } else {
        GameGrid(games: games).padding(.vertical, Layout.inset)
      }
    }
    .navigationTitle("Suche")
    .navigationSubtitle(searching ? "" : "\(games.count) Treffer für „\(query)“")
  }
}
