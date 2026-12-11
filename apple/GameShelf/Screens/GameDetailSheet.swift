import GameShelfCore
import SwiftUI

/// A game: cover, play button, emulator choice, saves, achievements, screenshots.
struct GameDetailSheet: View {
  let game: Game
  @EnvironmentObject private var app: AppState
  @ObservedObject private var library = Library.shared
  @ObservedObject private var downloads = Downloads.shared
  @ObservedObject private var emulators = Emulators.shared
  @Environment(\.dismiss) private var dismiss
  @State private var detail: GameDetail?
  @State private var error: String?
  @StateObject private var nav = NavLayer()

  private var shown: Game { detail?.game ?? game }
  private var choices: [EmulatorChoice] { emulators.choices(for: shown) }

  var body: some View {
    NavigationView {
      ScrollView {
        VStack(alignment: .leading, spacing: 22) {
          header
          actions
          if let detail {
            if !detail.achievements.isEmpty { achievements(detail.achievements) }
            if !detail.saves.isEmpty || !detail.states.isEmpty { saves(detail) }
            if !detail.screenshots.isEmpty { screenshots(detail.screenshots) }
          } else if let error {
            Label(error, systemImage: "wifi.exclamationmark").font(.footnote).foregroundColor(.secondary)
          } else {
            ProgressView().frame(maxWidth: .infinity)
          }
          if let summary = shown.summary {
            Text(summary).font(.callout).foregroundColor(.secondary)
          }
        }
        .padding()
      }
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .confirmationAction) {
          Button("Fertig") { dismiss() }
        }
      }
    }
    .navigationViewStyle(.stack)
    .task {
      do {
        let client = Servers.shared.client(for: game.serverId)
        detail = try await offMain { try client?.detail(game: game) }
      } catch {
        self.error = describe(error)
      }
    }
    .onAppear {
      nav.setList(["play", "download"])
      nav.focused = "play"
      nav.onConfirm = { id in
        switch id {
        case "play": app.play(shown)
        case "download": toggleDownload()
        default: break
        }
      }
      nav.onBack = { dismiss() }
    }
    .controllerLayer(nav)
  }

  private var header: some View {
    HStack(alignment: .bottom, spacing: 16) {
      GameCover(game: shown, width: 120)
      VStack(alignment: .leading, spacing: 4) {
        Text(shown.title).font(.title3.weight(.bold)).lineLimit(4)
        Text(shown.platformName).font(.subheadline).foregroundColor(.secondary)
        if let year = shown.year {
          Text(String(year)).font(.subheadline).foregroundColor(.secondary)
        }
        if let detail, !detail.genres.isEmpty {
          Text(detail.genres.prefix(3).joined(separator: " · ")).font(.caption).foregroundColor(.secondary)
        }
        if shown.sizeBytes > 0 {
          Text(Formatting.bytes(shown.sizeBytes)).font(.caption).foregroundColor(.secondary)
        }
      }
    }
  }

  private var actions: some View {
    VStack(alignment: .leading, spacing: 10) {
      HStack(spacing: 10) {
        Button {
          app.play(shown)
        } label: {
          Label(app.preparing?.id == shown.id ? "Startet …" : "Spielen", systemImage: "play.fill")
            .frame(maxWidth: .infinity)
        }
        .prominentButton()
        .controlSize(.large)
        .disabled(choices.isEmpty || app.preparing != nil)
        .controllerFocus("play", in: nav, cornerRadius: 22)

        Button {
          toggleDownload()
        } label: {
          if let progress = downloads.progress[shown.id] {
            ProgressView(value: progress).frame(width: 44)
          } else {
            Image(systemName: library.isDownloaded(shown) ? "trash" : "arrow.down.circle")
          }
        }
        .secondaryButton()
        .controlSize(.large)
        .controllerFocus("download", in: nav, cornerRadius: 22)
        .accessibilityLabel(library.isDownloaded(shown) ? "Download löschen" : "Laden")
      }
      if choices.isEmpty {
        Text(
          shown.multiFile
            ? "Spiele aus mehreren Dateien lassen sich noch nicht starten."
            : "Kein Emulator für \(shown.platformName) installiert."
        )
        .font(.caption).foregroundColor(.secondary)
      } else if choices.count > 1, let preferred = emulators.preferred(for: shown) {
        Menu {
          ForEach(choices) { choice in
            Button {
              emulators.setPreferred(choice, for: shown.platformSlug)
            } label: {
              if choice == preferred {
                Label("\(choice.displayName) – \(choice.subtitle)", systemImage: "checkmark")
              } else {
                Text("\(choice.displayName) – \(choice.subtitle)")
              }
            }
          }
        } label: {
          Label("Emulator: \(preferred.displayName)", systemImage: "cpu").font(.footnote)
        }
      } else if let only = choices.first {
        Label("Emulator: \(only.displayName)", systemImage: "cpu").font(.footnote).foregroundColor(.secondary)
      }
    }
  }

  private func toggleDownload() {
    if downloads.isActive(shown) {
      downloads.cancel(shown)
    } else if library.isDownloaded(shown) {
      library.removeDownload(shown)
    } else {
      Task {
        do { try await downloads.download(shown) } catch { app.message = describe(error) }
      }
    }
  }

  private func achievements(_ list: [Achievement]) -> some View {
    let earned = list.filter(\.earned).count
    let points = list.filter(\.earned).reduce(0) { $0 + Int($1.points) }
    return VStack(alignment: .leading, spacing: 10) {
      HStack {
        Text("Erfolge").font(.title3.weight(.bold))
        Spacer()
        Text("\(earned) von \(list.count) · \(points) Punkte").font(.caption).foregroundColor(.secondary)
      }
      ProgressView(value: Double(earned), total: Double(max(list.count, 1)))
      ForEach(list.sorted { $0.earned && !$1.earned }.prefix(30)) { achievement in
        HStack(spacing: 12) {
          RemoteImage(url: (achievement.earned ? achievement.badgeUrl : achievement.badgeLockedUrl ?? achievement.badgeUrl).flatMap(URL.init(string:)), maxPixel: 96) {
            Image(systemName: "trophy").foregroundColor(.secondary)
          }
          .frame(width: 40, height: 40)
          .clipShape(RoundedRectangle(cornerRadius: 6))
          .saturation(achievement.earned ? 1 : 0)
          VStack(alignment: .leading, spacing: 2) {
            Text(achievement.title).font(.subheadline.weight(.semibold))
            Text(achievement.description).font(.caption).foregroundColor(.secondary).lineLimit(2)
          }
          Spacer()
          VStack(alignment: .trailing, spacing: 2) {
            Text("\(achievement.points)").font(.caption.weight(.bold)).monospacedDigit()
            if achievement.earnedHardcore {
              Text("HC").font(.caption2.weight(.bold)).foregroundColor(.orange)
            } else if achievement.earned {
              Image(systemName: "checkmark.circle.fill").font(.caption).foregroundColor(.green)
            }
          }
        }
        .opacity(achievement.earned ? 1 : 0.6)
      }
      if list.count > 30 {
        Text("und \(list.count - 30) weitere").font(.caption).foregroundColor(.secondary)
      }
      Text("Erfolge freischalten geht vorerst in RetroArch; GameShelf zeigt den Stand von RetroAchievements über RomM.")
        .font(.caption2).foregroundColor(.secondary)
    }
  }

  private func saves(_ detail: GameDetail) -> some View {
    VStack(alignment: .leading, spacing: 8) {
      Text("Spielstände auf dem Server").font(.title3.weight(.bold))
      ForEach(detail.saves + detail.states, id: \.id) { save in
        HStack {
          Image(systemName: save.kind == .save ? "memorychip" : "camera.viewfinder").foregroundColor(.secondary)
          VStack(alignment: .leading, spacing: 1) {
            Text(save.fileName).font(.subheadline).lineLimit(1)
            Text([save.emulator, Formatting.relative(save.updatedAt), Formatting.bytes(save.sizeBytes)].compactMap { $0 }.joined(separator: " · "))
              .font(.caption).foregroundColor(.secondary)
          }
        }
      }
      Text("Spielstände werden vor dem Start geladen und nach dem Spielen hochgeladen.")
        .font(.caption2).foregroundColor(.secondary)
    }
  }

  private func screenshots(_ urls: [String]) -> some View {
    ScrollView(.horizontal, showsIndicators: false) {
      HStack(spacing: 10) {
        ForEach(urls, id: \.self) { url in
          RemoteImage(url: URL(string: url), maxPixel: 600) {
            Color.secondary.opacity(0.15)
          }
          .aspectRatio(4 / 3, contentMode: .fit)
          .frame(height: 140)
          .clipShape(RoundedRectangle(cornerRadius: 8))
        }
      }
    }
  }
}
