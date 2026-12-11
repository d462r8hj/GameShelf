import GameShelfCore
import SwiftUI

/// The games played or downloaded on this device.
struct LibraryView: View {
  enum Filter: String, CaseIterable, Identifiable {
    case all = "Alle"
    case downloaded = "Geladen"
    case achievements = "Erfolge"
    var id: String { rawValue }
  }

  @EnvironmentObject private var app: AppState
  @ObservedObject private var library = Library.shared
  @AppStorage("library.filter") private var filter = Filter.all
  @StateObject private var nav = NavLayer()

  private var games: [Game] {
    let ids = Servers.shared.servers.map(\.id)
    let all = library.entries.map(\.game).filter { ids.contains($0.serverId) }
    switch filter {
    case .all: return all
    case .downloaded: return all.filter { library.isDownloaded($0) }
    case .achievements: return all.filter { $0.raId != nil }
    }
  }

  var body: some View {
    NavigationView {
      GeometryReader { geometry in
        let columns = max(2, Int((geometry.size.width - 16) / 118))
        ScrollViewReader { proxy in
          ScrollView {
            Picker("Filter", selection: $filter) {
              ForEach(Filter.allCases) { Text($0.rawValue).tag($0) }
            }
            .pickerStyle(.segmented)
            .padding(.horizontal)

            if games.isEmpty {
              EmptyStateView(
                symbol: "square.stack",
                title: "Noch keine Spiele",
                message: "Spiele, die du startest oder lädst, erscheinen hier. Alle Spiele deines Servers findest du unter „Plattformen“."
              )
              .padding(.top, 40)
            } else {
              LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 14, alignment: .top), count: columns), spacing: 20) {
                ForEach(games) { game in
                  GameCard(game: game, width: (geometry.size.width - 32 - CGFloat(columns - 1) * 14) / CGFloat(columns), nav: nav)
                }
              }
              .padding()
            }
          }
          .modifier(FocusScroller(layer: nav, proxy: proxy))
        }
        .onAppear { updateNav(columns: columns) }
        .onChange(of: games.map(\.id)) { _ in updateNav(columns: columns) }
      }
      .navigationTitle("Bibliothek")
    }
    .navigationViewStyle(.stack)
    .controllerLayer(nav)
  }

  private func updateNav(columns: Int) {
    nav.setGrid(games.map(\.id), columns: columns)
    nav.onConfirm = { id in app.detail = games.first { $0.id == id } }
  }
}
