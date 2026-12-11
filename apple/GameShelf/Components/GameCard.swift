import GameShelfCore
import SwiftUI

/// Grid and shelf item: cover, title, platform, status.
struct GameCard: View {
  let game: Game
  var width: CGFloat = 110
  var nav: NavLayer?
  /// Focus id; differs from the game's id when a game shows up on two shelves.
  var focusID: String?

  @EnvironmentObject private var app: AppState
  @ObservedObject private var library = Library.shared
  @ObservedObject private var downloads = Downloads.shared

  var body: some View {
    Button {
      app.detail = game
    } label: {
      VStack(alignment: .leading, spacing: 5) {
        GameCover(game: game, width: width)
          .modifier(OptionalFocus(id: focusID ?? game.id, nav: nav))
        Text(game.title).font(.footnote.weight(.semibold)).lineLimit(2).foregroundColor(.primary)
        HStack(spacing: 4) {
          Text(game.platformName).lineLimit(1)
          Spacer(minLength: 0)
          if let progress = downloads.progress[game.id] {
            ProgressView(value: progress).frame(width: 28)
          } else if library.isDownloaded(game) {
            Image(systemName: "arrow.down.circle.fill")
          }
          if game.raId != nil {
            Image(systemName: "trophy.fill")
          }
        }
        .font(.caption2)
        .foregroundColor(.secondary)
      }
      .frame(width: width)
    }
    .buttonStyle(.plain)
    .contextMenu { GameMenuItems(game: game) }
  }
}

private struct OptionalFocus: ViewModifier {
  let id: String
  let nav: NavLayer?

  func body(content: Content) -> some View {
    if let nav {
      content.controllerFocus(id, in: nav)
    } else {
      content
    }
  }
}

struct GameMenuItems: View {
  let game: Game
  @EnvironmentObject private var app: AppState
  @ObservedObject private var library = Library.shared

  var body: some View {
    if Emulators.shared.isPlayable(game) {
      Button {
        app.play(game)
      } label: {
        Label("Spielen", systemImage: "play.fill")
      }
    }
    Button {
      app.detail = game
    } label: {
      Label("Details", systemImage: "info.circle")
    }
    if library.isDownloaded(game) {
      Button(role: .destructive) {
        library.removeDownload(game)
      } label: {
        Label("Download löschen", systemImage: "trash")
      }
    }
  }
}

/// A titled row of games that scrolls sideways, like a shelf in Apple Books.
struct ShelfRow: View {
  let id: String
  let title: String
  let games: [Game]
  var nav: NavLayer?

  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      Text(title).font(.title3.weight(.bold)).padding(.horizontal)
      ScrollViewReader { proxy in
        ScrollView(.horizontal, showsIndicators: false) {
          LazyHStack(alignment: .top, spacing: 14) {
            ForEach(games) { game in
              GameCard(game: game, nav: nav, focusID: ShelfRow.focusID(id, game))
            }
          }
          .padding(.horizontal)
          .padding(.vertical, 6)
        }
        .modifier(OptionalScroller(nav: nav, proxy: proxy, ids: Set(games.map { ShelfRow.focusID(id, $0) })))
      }
    }
  }

  static func focusID(_ shelf: String, _ game: Game) -> String { "\(shelf)|\(game.id)" }
}

private struct OptionalScroller: ViewModifier {
  let nav: NavLayer?
  let proxy: ScrollViewProxy
  let ids: Set<String>

  func body(content: Content) -> some View {
    if let nav {
      content.modifier(RowScroller(nav: nav, proxy: proxy, ids: ids))
    } else {
      content
    }
  }
}

private struct RowScroller: ViewModifier {
  @ObservedObject var nav: NavLayer
  let proxy: ScrollViewProxy
  let ids: Set<String>

  func body(content: Content) -> some View {
    content.onChange(of: nav.focused) { id in
      guard let id, ids.contains(id) else { return }
      withAnimation(.easeOut(duration: 0.15)) { proxy.scrollTo(id, anchor: .center) }
    }
  }
}
