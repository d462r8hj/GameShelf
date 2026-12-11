import GameShelfCore
import SwiftUI

/// The Settings window (⌘,): servers, emulators, storage.
struct MacSettingsView: View {
  var body: some View {
    TabView {
      ServersPane().tabItem { Label("Server", systemImage: "server.rack") }
      CoresPane().tabItem { Label("Emulatoren", systemImage: "cpu") }
      StoragePane().tabItem { Label("Speicher", systemImage: "internaldrive") }
    }
    .frame(width: 620, height: 460)
  }
}

private struct ServersPane: View {
  @EnvironmentObject private var servers: Servers
  @EnvironmentObject private var app: MacAppState
  @State private var name = ""
  @State private var url = ""
  @State private var user = ""
  @State private var secret = ""
  @State private var useToken = false
  @State private var saving = false
  @State private var error: String?

  var body: some View {
    Form {
      if !servers.servers.isEmpty {
        Section("Verbunden") {
          ForEach(servers.servers, id: \.id) { server in
            HStack {
              VStack(alignment: .leading, spacing: 2) {
                Text(server.name)
                Text(server.user.isEmpty ? server.url : "\(server.user) · \(server.url)")
                  .font(.caption)
                  .foregroundStyle(Theme.tertiary)
              }
              Spacer()
              Button("Entfernen", role: .destructive) { servers.remove(server) }
            }
          }
        }
      }
      Section("RomM-Server hinzufügen") {
        TextField("Name", text: $name, prompt: Text("RomM"))
        TextField("Adresse", text: $url, prompt: Text(verbatim: "nas.local:8080"))
        Picker("Anmeldung", selection: $useToken) {
          Text("Benutzer und Passwort").tag(false)
          Text("API-Token").tag(true)
        }
        .pickerStyle(.segmented)
        if !useToken {
          TextField("Benutzer", text: $user)
        }
        SecureField(useToken ? "Token" : "Passwort", text: $secret)
        if let error {
          Text(error).foregroundStyle(Theme.warning).font(.callout)
        }
        HStack {
          Spacer()
          if saving { ProgressView().controlSize(.small) }
          Button("Verbinden") { Task { await save() } }
            .keyboardShortcut(.defaultAction)
            .disabled(url.trimmingCharacters(in: .whitespaces).isEmpty || saving)
        }
      }
    }
    .formStyle(.grouped)
  }

  private func save() async {
    saving = true
    error = nil
    defer { saving = false }
    let server = ServerConfig(
      id: servers.newID(), kind: .romm,
      name: name.trimmingCharacters(in: .whitespaces).isEmpty ? "RomM" : name.trimmingCharacters(in: .whitespaces),
      url: normalizeServerUrl(input: url.trimmingCharacters(in: .whitespaces)),
      user: useToken ? "" : user.trimmingCharacters(in: .whitespaces))
    do {
      try await servers.save(server, secret: secret)
      name = ""; url = ""; user = ""; secret = ""
      await app.refresh()
    } catch {
      self.error = describe(error)
    }
  }
}

private struct CoresPane: View {
  @EnvironmentObject private var emulators: Emulators
  @EnvironmentObject private var app: MacAppState

  var body: some View {
    Form {
      Section {
        ForEach(emulators.available, id: \.name) { core in
          HStack {
            VStack(alignment: .leading, spacing: 2) {
              Text(core.displayName)
              Text(platformList(core) + (core.nonCommercial ? " · nur nichtkommerziell" : ""))
                .font(.caption)
                .foregroundStyle(Theme.tertiary)
                .lineLimit(1)
            }
            Spacer()
            if emulators.downloading.contains(core.name) {
              ProgressView().controlSize(.small)
            } else if emulators.isInstalled(core.name) {
              Image(systemName: "checkmark.circle.fill").foregroundStyle(Theme.positive)
            } else {
              Button("Laden") { download([core.name]) }
            }
          }
        }
      } header: {
        HStack {
          Text("RetroArch-Cores")
          Spacer()
          Button("Alle laden") {
            download(emulators.available.map(\.name).filter { !emulators.isInstalled($0) })
          }
          .disabled(emulators.available.allSatisfy { emulators.isInstalled($0.name) })
        }
      } footer: {
        Text("Cores kommen vom libretro-Buildbot und liegen in ~/Library/Application Support/GameShelf/cores. NES und Game Boy laufen auch ohne Core. Beim Spielen lädt GameShelf einen fehlenden Core selbst.")
          .font(.caption)
          .foregroundStyle(Theme.tertiary)
      }
    }
    .formStyle(.grouped)
  }

  private func platformList(_ core: CoreDescriptor) -> String {
    core.platforms.prefix(4).joined(separator: ", ")
  }

  private func download(_ names: [String]) {
    Task {
      for name in names {
        do { try await emulators.download(name) } catch { app.message = describe(error) }
      }
    }
  }
}

private struct StoragePane: View {
  @ObservedObject private var library = Library.shared
  @State private var confirm = false

  var body: some View {
    Form {
      Section("Daten") {
        LabeledContent("Ordner") {
          Button("Im Finder zeigen") { NSWorkspace.shared.activateFileViewerSelecting([Paths.data]) }
        }
        LabeledContent("Geladene Spiele", value: Formatting.bytes(library.store?.downloadsSize() ?? 0))
        LabeledContent("BIOS-Dateien") {
          Button("Ordner öffnen") {
            let url = URL(fileURLWithPath: library.store?.systemDir() ?? Paths.data.path)
            try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            NSWorkspace.shared.open(url)
          }
        }
      }
      Section {
        Button("Alle Downloads löschen …", role: .destructive) { confirm = true }
      } footer: {
        Text("Spielstände und Zustände bleiben erhalten.").font(.caption).foregroundStyle(Theme.tertiary)
      }
      Section("Steuerung") {
        Text("Controller: Bluetooth-, USB- und MFi-Controller. Tastatur: Pfeile, X = A, Z = B, S = X, A = Y, Q/W = L/R, Return = Start, rechte Umschalttaste = Select. ⌘P pausiert, ⌘S speichert den Zustand.")
          .font(.callout)
          .foregroundStyle(Theme.secondary)
      }
      Section {
        LabeledContent("Version", value: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "–")
      }
    }
    .formStyle(.grouped)
    .confirmationDialog("Alle geladenen Spiele löschen?", isPresented: $confirm) {
      Button("Löschen", role: .destructive) {
        _ = try? library.store?.deleteAllDownloads()
        library.reload()
      }
    }
  }
}
