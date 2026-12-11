import GameShelfCore
import SwiftUI

/// "Jetzt spielen": the last game, recently played games and what is new on
/// each server, like "Jetzt lesen" in BookShelf.
struct HomeView: View {
  @EnvironmentObject private var app: AppState
  @EnvironmentObject private var servers: Servers
  @ObservedObject private var library = Library.shared
  @State private var shelves: [String: [Shelf]] = [:]
  @State private var users: [String: UserInfo] = [:]
  @State private var errors: [String: String] = [:]
  @State private var showsSettings = false
  @StateObject private var nav = NavLayer()

  private var recent: [Game] { Array(library.continuePlaying.dropFirst().prefix(20)).map(\.game) }

  /// Every row on screen, with its focus ids and games, for the controller.
  private var rows: [(id: String, title: String, games: [Game])] {
    var rows: [(String, String, [Game])] = []
    if !recent.isEmpty { rows.append(("recent", "Zuletzt gespielt", recent)) }
    for server in servers.servers {
      for shelf in shelves[server.id] ?? [] {
        let title = servers.servers.count > 1 ? "\(shelfTitle(shelf)) · \(server.displayName)" : shelfTitle(shelf)
        rows.append(("\(server.id)-\(shelf.id)", title, shelf.games))
      }
    }
    return rows
  }

  var body: some View {
    NavigationView {
      ScrollViewReader { proxy in
        ScrollView {
          VStack(alignment: .leading, spacing: 26) {
            if servers.servers.isEmpty {
              welcome
            } else {
              if let current = library.continuePlaying.first {
                CurrentGameCard(entry: current)
                  .controllerFocus("current", in: nav, cornerRadius: 22)
                  .padding(.horizontal)
              }
              ForEach(rows, id: \.id) { row in
                ShelfRow(id: row.id, title: row.title, games: row.games, nav: nav)
              }
              ForEach(servers.servers) { server in
                if let user = users[server.id], user.gamesWithAchievements > 0 {
                  AchievementsSummary(user: user, server: server.displayName).padding(.horizontal)
                }
                if let error = errors[server.id] {
                  Label("\(server.displayName): \(error)", systemImage: "wifi.exclamationmark")
                    .font(.footnote)
                    .foregroundColor(.secondary)
                    .padding(.horizontal)
                }
              }
            }
          }
          .padding(.vertical)
        }
        .modifier(FocusScroller(layer: nav, proxy: proxy))
      }
      .navigationTitle("Jetzt spielen")
      .toolbar {
        ToolbarItem(placement: .navigationBarTrailing) {
          Button {
            showsSettings = true
          } label: {
            Image(systemName: "gearshape")
          }
          .accessibilityLabel("Einstellungen")
        }
      }
      .refreshable { await load() }
      .task(id: servers.servers.map(\.id)) { await load() }
      .sheet(isPresented: $showsSettings) {
        SettingsView().environmentObject(servers)
      }
    }
    .navigationViewStyle(.stack)
    .onAppear(perform: updateNav)
    .onChange(of: rows.map(\.id)) { _ in updateNav() }
    .onChange(of: library.entries) { _ in updateNav() }
    .controllerLayer(nav)
  }

  private func updateNav() {
    var navRows: [[String]] = []
    if library.continuePlaying.first != nil { navRows.append(["current"]) }
    for row in rows { navRows.append(row.games.map { ShelfRow.focusID(row.id, $0) }) }
    nav.rows = navRows
    nav.onConfirm = { id in
      if id == "current", let game = library.continuePlaying.first?.game {
        app.play(game)
      } else if let game = rows.flatMap({ row in row.games.map { (ShelfRow.focusID(row.id, $0), $0) } }).first(where: { $0.0 == id })?.1 {
        app.detail = game
      }
    }
    nav.onOptions = { showsSettings = true }
  }

  private func shelfTitle(_ shelf: Shelf) -> String {
    switch shelf.id {
    case "recent": return "Neu hinzugefügt"
    case "favourites": return "Favoriten"
    case "achievements": return "Mit Erfolgen"
    default: return shelf.title
    }
  }

  private var welcome: some View {
    VStack(spacing: 18) {
      Image(systemName: "gamecontroller.fill")
        .font(.system(size: 56))
        .foregroundColor(.accentColor)
        .padding(.top, 40)
      Text("Willkommen bei GameShelf").font(.title2.weight(.bold))
      Text("Verbinde deinen RomM-Server, um deine Spiele, Spielstände und Erfolge auf dieses Gerät zu holen.")
        .multilineTextAlignment(.center)
        .foregroundColor(.secondary)
      Button {
        showsSettings = true
      } label: {
        Label("Server hinzufügen", systemImage: "plus").padding(.horizontal, 8)
      }
      .prominentButton()
      .controlSize(.large)
    }
    .padding(32)
    .frame(maxWidth: .infinity)
  }

  private func load() async {
    for server in servers.servers {
      guard let client = servers.client(for: server.id) else { continue }
      do {
        shelves[server.id] = try await offMain { try client.homeShelves() }
        errors[server.id] = nil
        users[server.id] = try? await offMain { try client.user() }
      } catch {
        errors[server.id] = describe(error)
      }
    }
  }
}

/// Large card for the last game, as at the top of Apple Books.
struct CurrentGameCard: View {
  let entry: LibraryEntry
  @EnvironmentObject private var app: AppState

  var body: some View {
    Button {
      app.play(entry.game)
    } label: {
      HStack(alignment: .bottom, spacing: 16) {
        GameCover(game: entry.game, width: 105)
        VStack(alignment: .leading, spacing: 6) {
          Text("ZULETZT GESPIELT").font(.caption2.weight(.bold)).foregroundColor(.secondary)
          Text(entry.game.title).font(.title3.weight(.semibold)).lineLimit(3)
          Text(entry.game.platformName).font(.subheadline).foregroundColor(.secondary).lineLimit(1)
          Spacer(minLength: 6)
          HStack {
            if entry.playSeconds > 0 {
              Text(Formatting.playTime(entry.playSeconds)).font(.caption).foregroundColor(.secondary)
            }
            Spacer()
            Text("Weiterspielen")
              .font(.footnote.weight(.semibold))
              .padding(.horizontal, 12)
              .padding(.vertical, 6)
              .foregroundColor(.white)
              .background(Color.accentColor, in: Capsule())
          }
        }
        .frame(maxHeight: 140, alignment: .top)
      }
      .padding(14)
      .glassPanel(cornerRadius: 22)
    }
    .buttonStyle(.plain)
    .contextMenu { GameMenuItems(game: entry.game) }
  }
}

struct AchievementsSummary: View {
  let user: UserInfo
  let server: String

  var body: some View {
    HStack(spacing: 12) {
      Image(systemName: "trophy.fill").font(.title2).foregroundColor(.yellow)
      VStack(alignment: .leading, spacing: 2) {
        Text("\(user.achievementsEarned) Erfolge in \(user.gamesWithAchievements) Spielen").font(.subheadline.weight(.semibold))
        Text(user.raUser.map { "RetroAchievements: \($0) · \(server)" } ?? server).font(.caption).foregroundColor(.secondary)
      }
      Spacer()
    }
    .padding(14)
    .glassPanel(cornerRadius: 18)
  }
}
