import GameShelfCore
import SwiftUI

/// All platforms of all servers; playable ones first.
struct PlatformsView: View {
  @EnvironmentObject private var servers: Servers
  @State private var platforms: [String: [Platform]] = [:]
  @State private var errors: [String: String] = [:]
  @State private var opened: Platform?
  @StateObject private var nav = NavLayer()

  private var all: [Platform] { servers.servers.flatMap { platforms[$0.id] ?? [] } }

  var body: some View {
    NavigationView {
      ScrollViewReader { proxy in
        List {
          ForEach(servers.servers) { server in
            Section(servers.servers.count > 1 ? server.displayName : "") {
              ForEach(platforms[server.id] ?? []) { platform in
                NavigationLink(tag: platform, selection: $opened) {
                  PlatformGamesView(platform: platform)
                } label: {
                  PlatformRow(platform: platform)
                }
                .controllerFocus(platform.id + platform.serverId, in: nav, cornerRadius: 8)
              }
              if let error = errors[server.id] {
                Label(error, systemImage: "wifi.exclamationmark").font(.footnote).foregroundColor(.secondary)
              }
            }
          }
          if servers.servers.isEmpty {
            EmptyStateView(symbol: "server.rack", title: "Kein Server", message: "Füge unter „Jetzt spielen“ → Einstellungen einen RomM-Server hinzu.")
          }
        }
        .listStyle(.insetGrouped)
        .modifier(FocusScroller(layer: nav, proxy: proxy))
      }
      .navigationTitle("Plattformen")
      .refreshable { await load() }
      .task(id: servers.servers.map(\.id)) { await load() }
    }
    .navigationViewStyle(.stack)
    .controllerLayer(nav)
  }

  private func load() async {
    for server in servers.servers {
      guard let client = servers.client(for: server.id) else { continue }
      do {
        platforms[server.id] = try await offMain { try client.platforms() }
        errors[server.id] = nil
      } catch {
        errors[server.id] = describe(error)
      }
    }
    nav.setList(all.map { $0.id + $0.serverId })
    nav.onConfirm = { id in opened = all.first { $0.id + $0.serverId == id } }
  }
}


private struct PlatformRow: View {
  let platform: Platform

  private var playable: Bool {
    platform.system != nil || Emulators.shared.installed.contains { $0.descriptor.platforms.contains(platform.slug.lowercased()) }
  }

  var body: some View {
    HStack(spacing: 12) {
      RemoteImage(url: platform.logoUrl.flatMap(URL.init(string:)), maxPixel: 96) {
        Image(systemName: "gamecontroller").foregroundColor(.secondary)
      }
      .aspectRatio(contentMode: .fit)
      .frame(width: 32, height: 32)
      VStack(alignment: .leading, spacing: 2) {
        Text(platform.name).font(.body)
        Text("\(platform.gameCount) Spiele").font(.caption).foregroundColor(.secondary)
      }
      Spacer()
      if playable {
        Image(systemName: "play.circle.fill").foregroundColor(.accentColor).accessibilityLabel("Spielbar")
      }
    }
  }
}

/// The games of one platform, paged.
struct PlatformGamesView: View {
  let platform: Platform
  @EnvironmentObject private var app: AppState
  @Environment(\.dismiss) private var dismiss
  @State private var games: [Game] = []
  @State private var total: UInt32 = 0
  @State private var loading = false
  @State private var error: String?
  @StateObject private var nav = NavLayer()

  var body: some View {
    GeometryReader { geometry in
      let columns = max(2, Int((geometry.size.width - 16) / 118))
      let width = (geometry.size.width - 32 - CGFloat(columns - 1) * 14) / CGFloat(columns)
      ScrollViewReader { proxy in
        ScrollView {
          LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 14, alignment: .top), count: columns), spacing: 20) {
            ForEach(games) { game in
              GameCard(game: game, width: width, nav: nav)
                .onAppear { if game.id == games.last?.id { Task { await loadMore() } } }
            }
          }
          .padding()
          if loading { ProgressView().padding() }
          if let error { Text(error).font(.footnote).foregroundColor(.secondary).padding() }
        }
        .modifier(FocusScroller(layer: nav, proxy: proxy))
      }
      .onChange(of: games.count) { _ in updateNav(columns: columns) }
      .onAppear { updateNav(columns: columns) }
    }
    .navigationTitle(platform.name)
    .navigationBarTitleDisplayMode(.inline)
    .task { if games.isEmpty { await loadMore() } }
    .controllerLayer(nav)
  }

  private func updateNav(columns: Int) {
    nav.setGrid(games.map(\.id), columns: columns)
    nav.onConfirm = { id in app.detail = games.first { $0.id == id } }
    nav.onBack = { dismiss() }
    // Load the next page when the focus reaches the end.
    if let focused = nav.focused, focused == games.last?.id { Task { await loadMore() } }
  }

  private func loadMore() async {
    guard !loading, games.isEmpty || UInt32(games.count) < total,
      let client = Servers.shared.client(for: platform.serverId)
    else { return }
    loading = true
    defer { loading = false }
    do {
      let offset = UInt32(games.count)
      let page = try await offMain { try client.games(platformId: platform.id, offset: offset) }
      games += page.games.filter { new in !games.contains { $0.id == new.id } }
      total = page.total
      error = nil
    } catch {
      self.error = describe(error)
    }
  }
}
