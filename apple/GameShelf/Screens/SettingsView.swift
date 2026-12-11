import GameShelfCore
import SwiftUI

struct SettingsView: View {
  @EnvironmentObject private var servers: Servers
  @ObservedObject private var library = Library.shared
  @ObservedObject private var controllers = Controllers.shared
  @Environment(\.dismiss) private var dismiss
  @State private var editing: ServerConfig?
  @State private var adding = false
  @State private var downloadsSize: UInt64 = 0
  @StateObject private var nav = NavLayer()

  var body: some View {
    NavigationView {
      Form {
        Section("Server") {
          ForEach(servers.servers) { server in
            Button {
              editing = server
            } label: {
              VStack(alignment: .leading, spacing: 2) {
                Text(server.displayName).foregroundColor(.primary)
                Text("RomM · \(server.url)").font(.caption).foregroundColor(.secondary)
              }
            }
            .controllerFocus(server.id, in: nav, cornerRadius: 8)
          }
          .onDelete { offsets in offsets.map { servers.servers[$0] }.forEach(servers.remove) }
          Button {
            adding = true
          } label: {
            Label("Server hinzufügen", systemImage: "plus")
          }
          .controllerFocus("add", in: nav, cornerRadius: 8)
        }

        Section {
          if let name = controllers.name {
            Label(name, systemImage: "gamecontroller.fill")
          } else {
            Label("Kein Controller verbunden", systemImage: "gamecontroller").foregroundColor(.secondary)
          }
        } header: {
          Text("Controller")
        } footer: {
          Text("Koppeln unter Einstellungen → Bluetooth (Xbox, PlayStation, 8BitDo, MFi). Im Menü: Steuerkreuz, A wählt, B zurück, L/R wechselt den Tab. Im Spiel: Home oder Select + Start pausiert.")
        }

        Section {
          NavigationLink("Emulatoren je Plattform") { EmulatorSettingsView() }
          ForEach(Emulators.shared.installed, id: \.descriptor.name) { core in
            HStack {
              Text(core.descriptor.displayName)
              Spacer()
              Text(tierName(core.descriptor.tier)).font(.caption).foregroundColor(.secondary)
            }
          }
        } header: {
          Text("RetroArch-Cores (\(Emulators.shared.installed.count))")
        } footer: {
          Text("Dazu kommen die eingebauten Rust-Emulatoren für NES und Game Boy. Weitere Cores werden beim Bauen mit apple/import-cores.sh importiert. BIOS-Dateien gehören in den Ordner „system“ der App (Dateien-App).")
        }

        Section("Speicher") {
          HStack {
            Text("Geladene Spiele")
            Spacer()
            Text(Formatting.bytes(downloadsSize)).foregroundColor(.secondary)
          }
          Button("Alle Downloads löschen", role: .destructive) {
            _ = try? library.store?.deleteAllDownloads()
            downloadsSize = library.store?.downloadsSize() ?? 0
            library.objectWillChange.send()
          }
        }

        Section("Über") {
          HStack {
            Text("GameShelf")
            Spacer()
            Text("\(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "") · Kern \(coreVersion())")
              .foregroundColor(.secondary)
          }
        }
      }
      .navigationTitle("Einstellungen")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .confirmationAction) {
          Button("Fertig") { dismiss() }
        }
      }
      .sheet(isPresented: $adding) { ServerEditor(server: nil).environmentObject(servers) }
      .sheet(item: $editing) { ServerEditor(server: $0).environmentObject(servers) }
      .onAppear {
        downloadsSize = library.store?.downloadsSize() ?? 0
        updateNav()
      }
      .onChange(of: servers.servers.map(\.id)) { _ in updateNav() }
    }
    .navigationViewStyle(.stack)
    .controllerLayer(nav)
  }

  private func updateNav() {
    nav.setList(servers.servers.map(\.id) + ["add"])
    nav.onConfirm = { id in
      if id == "add" { adding = true } else { editing = servers.servers.first { $0.id == id } }
    }
    nav.onBack = { dismiss() }
  }

  private func tierName(_ tier: PerformanceTier) -> String {
    switch tier {
    case .light: return "leicht"
    case .medium: return "mittel"
    case .heavy: return "anspruchsvoll"
    case .desktop: return "nur Desktop"
    }
  }
}

/// Which emulator plays each platform.
struct EmulatorSettingsView: View {
  @ObservedObject private var emulators = Emulators.shared

  var body: some View {
    List {
      ForEach(emulators.platformSlugs, id: \.self) { slug in
        let probe = Game(
          id: "", serverId: "", remoteId: "", platformId: "", platformName: slug, platformSlug: slug, title: "",
          fileName: "x.\(slug == "nes" ? "nes" : slug == "gb" ? "gb" : slug == "gbc" ? "gbc" : "bin")", sizeBytes: 0,
          coverUrl: nil, summary: nil, year: nil, raId: nil, system: nil, multiFile: false)
        let choices = emulators.choices(for: probe)
        if !choices.isEmpty {
          Picker(slug, selection: Binding(
            get: { emulators.preferred(for: probe)?.tag ?? "" },
            set: { tag in if let choice = choices.first(where: { $0.tag == tag }) { emulators.setPreferred(choice, for: slug) } }
          )) {
            ForEach(choices) { Text($0.displayName).tag($0.tag) }
          }
        }
      }
    }
    .navigationTitle("Emulatoren")
  }
}

struct ServerEditor: View {
  let server: ServerConfig?
  @EnvironmentObject private var servers: Servers
  @Environment(\.dismiss) private var dismiss
  @State private var name = ""
  @State private var url = ""
  @State private var user = ""
  @State private var secret = ""
  @State private var useToken = false
  @State private var checking = false
  @State private var error: String?

  var body: some View {
    NavigationView {
      Form {
        Section {
          TextField("Name (optional)", text: $name)
          TextField("Adresse, z. B. http://nas:8080", text: $url)
            .keyboardType(.URL).textInputAutocapitalization(.never).disableAutocorrection(true)
        } footer: {
          Text("Die Adresse deines RomM-Servers. Weitere Dienste (z. B. Gaseous, Retrom) sind geplant.")
        }
        Section {
          Toggle("Mit API-Token anmelden", isOn: $useToken)
          if !useToken {
            TextField("Benutzername", text: $user).textInputAutocapitalization(.never).disableAutocorrection(true)
          }
          SecureField(useToken ? "API-Token" : "Passwort", text: $secret)
        }
        if let error {
          Text(error).foregroundColor(.red).font(.footnote)
        }
      }
      .navigationTitle(server == nil ? "Server hinzufügen" : "Server")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) { Button("Abbrechen") { dismiss() } }
        ToolbarItem(placement: .confirmationAction) {
          if checking { ProgressView() } else { Button("Sichern") { save() }.disabled(url.isEmpty || secret.isEmpty) }
        }
      }
      .onAppear {
        guard let server else { return }
        name = server.name
        url = server.url
        user = server.user
        useToken = server.user.isEmpty
        secret = servers.secret(for: server.id)
      }
    }
  }

  private func save() {
    let config = ServerConfig(
      id: server?.id ?? servers.newID(), kind: .romm, name: name, url: normalizeServerUrl(input: url),
      user: useToken ? "" : user.trimmingCharacters(in: .whitespaces))
    checking = true
    error = nil
    Task {
      defer { checking = false }
      do {
        try await servers.save(config, secret: secret)
        dismiss()
      } catch {
        self.error = describe(error)
      }
    }
  }
}
