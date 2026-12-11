import GameShelfCore
import SwiftUI

/// A game's page: cover and actions on top, then achievements, saves and
/// screenshots as flat sections.
struct MacGameDetailView: View {
  @EnvironmentObject private var app: MacAppState
  @EnvironmentObject private var servers: Servers
  @EnvironmentObject private var emulators: Emulators
  @ObservedObject private var library = Library.shared
  @ObservedObject private var downloads = Downloads.shared
  let game: Game
  @State private var detail: GameDetail?
  @State private var error: String?

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 28) {
        header
        if let detail {
          if !detail.achievements.isEmpty { achievements(detail.achievements) }
          if !detail.saves.isEmpty || !detail.states.isEmpty { saves(detail) }
          if !detail.screenshots.isEmpty { screenshots(detail.screenshots) }
        } else if let error {
          Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(Theme.warning)
        } else {
          ProgressView().frame(maxWidth: .infinity)
        }
      }
      .padding(Layout.inset)
      .frame(maxWidth: 980, alignment: .leading)
    }
    .navigationTitle(game.title)
    .task(id: game.id) { await load() }
  }

  private var header: some View {
    HStack(alignment: .top, spacing: 24) {
      GameCover(game: game, width: 200, cornerRadius: 10)
      VStack(alignment: .leading, spacing: 10) {
        Text(game.title)
          .font(.system(size: 26, weight: .semibold, design: .rounded))
          .foregroundStyle(Theme.text)
          .textSelection(.enabled)
        Text(metadata)
          .font(.callout)
          .foregroundStyle(Theme.secondary)
        actions.padding(.top, 4)
        if let summary = detail?.game.summary ?? game.summary, !summary.isEmpty {
          Text(summary)
            .font(.body)
            .foregroundStyle(Theme.secondary)
            .lineSpacing(2)
            .textSelection(.enabled)
            .padding(.top, 6)
        }
      }
      Spacer(minLength: 0)
    }
  }

  private var metadata: String {
    var parts = [game.platformName]
    if let year = game.year { parts.append(String(year)) }
    if let detail, !detail.genres.isEmpty { parts.append(detail.genres.prefix(3).joined(separator: ", ")) }
    if let company = detail?.companies.first { parts.append(company) }
    parts.append(Formatting.bytes(game.sizeBytes))
    return parts.joined(separator: " · ")
  }

  private var actions: some View {
    HStack(spacing: 10) {
      Button {
        app.play(game)
      } label: {
        Label(app.preparing?.id == game.id ? "Wird vorbereitet …" : "Spielen", systemImage: "play.fill")
          .frame(minWidth: 90)
      }
      .buttonStyle(.borderedProminent)
      .controlSize(.large)
      .keyboardShortcut(.defaultAction)
      .disabled(app.preparing != nil || game.multiFile)

      if let progress = downloads.progress[game.id] {
        ProgressView(value: progress).frame(width: 120)
        Button("Abbrechen") { downloads.cancel(game) }
      } else if library.isDownloaded(game) {
        Button("Download löschen", role: .destructive) { library.removeDownload(game) }
          .controlSize(.large)
      } else {
        Button {
          Task {
            do { try await downloads.download(game) } catch { app.message = describe(error) }
          }
        } label: {
          Label("Laden", systemImage: "arrow.down.circle")
        }
        .controlSize(.large)
      }

      emulatorMenu
    }
  }

  private var emulatorMenu: some View {
    let choices = emulators.choices(for: game)
    let current = emulators.preferred(for: game)
    let missing = emulators.available.filter {
      $0.platforms.contains(game.platformSlug.lowercased()) && !emulators.isInstalled($0.name)
    }
    return Menu {
      if !choices.isEmpty {
        Section("Emulator") {
          ForEach(choices) { choice in
            Button {
              emulators.setPreferred(choice, for: game.platformSlug)
            } label: {
              if choice.tag == current?.tag {
                Label(choice.displayName, systemImage: "checkmark")
              } else {
                Text(choice.displayName)
              }
            }
          }
        }
      }
      if !missing.isEmpty {
        Section("Weitere Cores laden") {
          ForEach(missing, id: \.name) { core in
            Button("\(core.displayName) laden") {
              Task {
                do { try await emulators.download(core.name) } catch { app.message = describe(error) }
              }
            }
          }
        }
      }
    } label: {
      Text(current?.displayName ?? "Emulator")
    }
    .menuStyle(.button)
    .controlSize(.large)
    .fixedSize()
  }

  private func achievements(_ list: [Achievement]) -> some View {
    let earned = list.filter(\.earned)
    let points = earned.reduce(0) { $0 + Int($1.points) }
    return VStack(alignment: .leading, spacing: 10) {
      HStack(alignment: .firstTextBaseline) {
        Text("Erfolge").sectionTitle()
        Text("\(earned.count) von \(list.count) · \(points) Punkte")
          .font(.callout.monospacedDigit())
          .foregroundStyle(Theme.tertiary)
      }
      ProgressView(value: Double(earned.count), total: Double(max(list.count, 1)))
        .tint(Theme.positive)
      VStack(spacing: 0) {
        ForEach(list) { achievement in
          AchievementRow(achievement: achievement)
          Divider()
        }
      }
    }
  }

  private func saves(_ detail: GameDetail) -> some View {
    VStack(alignment: .leading, spacing: 10) {
      Text("Spielstände auf dem Server").sectionTitle()
      VStack(spacing: 0) {
        ForEach(detail.saves + detail.states, id: \.id) { save in
          HStack {
            Image(systemName: save.kind == .save ? "memorychip" : "clock.arrow.circlepath")
              .foregroundStyle(Theme.tertiary)
              .frame(width: 22)
            VStack(alignment: .leading, spacing: 2) {
              Text(save.fileName).font(.body).foregroundStyle(Theme.text)
              Text("\(save.emulator ?? "unbekannter Emulator") · \(Formatting.relative(save.updatedAt))")
                .font(.caption)
                .foregroundStyle(Theme.tertiary)
            }
            Spacer()
            Text(Formatting.bytes(save.sizeBytes))
              .font(.callout.monospacedDigit())
              .foregroundStyle(Theme.secondary)
          }
          .padding(.vertical, 8)
          Divider()
        }
      }
    }
  }

  private func screenshots(_ urls: [String]) -> some View {
    VStack(alignment: .leading, spacing: 10) {
      Text("Bilder").sectionTitle()
      ScrollView(.horizontal, showsIndicators: false) {
        HStack(spacing: 12) {
          ForEach(urls, id: \.self) { url in
            RemoteImage(url: URL(string: url), maxPixel: 720) {
              Rectangle().fill(Theme.surface)
            }
            .aspectRatio(contentMode: .fill)
            .frame(width: 280, height: 210)
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
          }
        }
      }
    }
  }

  private func load() async {
    guard let client = servers.client(for: game.serverId) else { return }
    do {
      detail = try await offMain { try client.detail(game: game) }
    } catch {
      self.error = describe(error)
    }
  }
}

private struct AchievementRow: View {
  let achievement: Achievement

  var body: some View {
    HStack(spacing: 12) {
      let url = achievement.earned ? achievement.badgeUrl : (achievement.badgeLockedUrl ?? achievement.badgeUrl)
      RemoteImage(url: url.flatMap(URL.init(string:)), maxPixel: 96) {
        RoundedRectangle(cornerRadius: 6).fill(Theme.surface)
      }
      .frame(width: 40, height: 40)
      .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
      .saturation(achievement.earned ? 1 : 0)
      .opacity(achievement.earned ? 1 : 0.6)
      VStack(alignment: .leading, spacing: 2) {
        HStack(spacing: 6) {
          Text(achievement.title).font(.body.weight(.medium)).foregroundStyle(Theme.text)
          if achievement.earnedHardcore {
            Text("Hardcore")
              .font(.caption2.weight(.semibold))
              .padding(.horizontal, 5)
              .padding(.vertical, 1)
              .background(Capsule().fill(Theme.warning.opacity(0.15)))
              .foregroundStyle(Theme.warning)
          }
        }
        Text(achievement.description).font(.callout).foregroundStyle(Theme.secondary).lineLimit(2)
      }
      Spacer()
      if achievement.earned {
        Image(systemName: "checkmark.circle.fill").foregroundStyle(Theme.positive)
      }
      Text("\(achievement.points)")
        .font(.callout.monospacedDigit())
        .foregroundStyle(Theme.tertiary)
        .frame(width: 32, alignment: .trailing)
    }
    .padding(.vertical, 8)
  }
}
