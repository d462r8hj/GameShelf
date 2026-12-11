import Foundation
import GameShelfCore

/// One way to play a game: a built-in Rust emulator or an imported RetroArch core.
struct EmulatorChoice: Identifiable, Hashable {
  enum Kind: Hashable {
    case native(System)
    case core(name: String, path: String)
  }

  let kind: Kind
  let displayName: String
  let tier: PerformanceTier?

  var id: String { tag }

  /// Name stored with saves on the server and in the save file's name.
  var tag: String {
    switch kind {
    case .native(.nes): return "gameshelf-tetanes"
    case .native: return "gameshelf-mizu"
    case .core(let name, _): return name
    }
  }

  var subtitle: String {
    switch kind {
    case .native: return "Eingebaut (Rust)"
    case .core: return tier == .heavy ? "RetroArch-Core · anspruchsvoll" : "RetroArch-Core"
    }
  }

  func emulatorKind(systemDir: String) -> EmulatorKind {
    switch kind {
    case .native(let system): return .native(system: system)
    case .core(_, let path): return .libretro(corePath: path, systemDir: systemDir, options: [])
    }
  }
}

/// The RetroArch cores imported into this build (see apple/import-cores.sh),
/// matched with the Rust catalog, and the user's choice per platform.
@MainActor
final class Emulators: ObservableObject {
  static let shared = Emulators()

  struct InstalledCore: Hashable {
    let descriptor: CoreDescriptor
    let path: String
  }

  private struct ManifestEntry: Decodable {
    let name: String
    let framework: String
  }

  let installed: [InstalledCore]
  @Published private var revision = 0

  private init() {
    let catalog = coreCatalog()
    var result: [InstalledCore] = []
    if let url = Bundle.main.url(forResource: "cores", withExtension: "json"),
      let data = try? Data(contentsOf: url),
      let manifest = try? JSONDecoder().decode([ManifestEntry].self, from: data),
      let frameworks = Bundle.main.privateFrameworksURL
    {
      for entry in manifest {
        let binary = frameworks.appendingPathComponent(entry.framework)
          .appendingPathComponent((entry.framework as NSString).deletingPathExtension)
        guard FileManager.default.fileExists(atPath: binary.path) else { continue }
        // Cores imported by hand that the catalog does not know play nothing by platform.
        let descriptor =
          catalog.first { $0.name == entry.name }
          ?? CoreDescriptor(
            name: entry.name, displayName: entry.name, platforms: [], tier: .medium, bios: [],
            nonCommercial: false, iosUnsupported: false)
        result.append(InstalledCore(descriptor: descriptor, path: binary.path))
      }
    }
    // Catalog order is the order of preference.
    installed = result.sorted { a, b in
      (catalog.firstIndex { $0.name == a.descriptor.name } ?? .max)
        < (catalog.firstIndex { $0.name == b.descriptor.name } ?? .max)
    }
  }

  /// Every emulator that plays the game, preferred first.
  func choices(for game: Game) -> [EmulatorChoice] {
    guard !game.multiFile else { return [] }
    let slug = game.platformSlug.lowercased()
    var choices = installed
      .filter { $0.descriptor.platforms.contains(slug) }
      .map {
        EmulatorChoice(
          kind: .core(name: $0.descriptor.name, path: $0.path), displayName: $0.descriptor.displayName,
          tier: $0.descriptor.tier)
      }
    if let system = game.system ?? nativeSystemForFile(fileName: game.fileName) {
      let name = system == .nes ? "TetaNES" : "Mizu"
      choices.append(EmulatorChoice(kind: .native(system), displayName: name, tier: .light))
    }
    return choices
  }

  func isPlayable(_ game: Game) -> Bool { !choices(for: game).isEmpty }

  /// The emulator to use: the one picked for the platform, else the first.
  func preferred(for game: Game) -> EmulatorChoice? {
    let choices = choices(for: game)
    let picked = UserDefaults.standard.string(forKey: key(game.platformSlug))
    return choices.first { $0.tag == picked } ?? choices.first
  }

  func setPreferred(_ choice: EmulatorChoice, for slug: String) {
    UserDefaults.standard.set(choice.tag, forKey: key(slug))
    revision += 1
  }

  /// Platforms with at least one emulator, for Settings.
  var platformSlugs: [String] {
    var slugs = Set(installed.flatMap(\.descriptor.platforms))
    slugs.formUnion(["nes", "gb", "gbc"])
    return slugs.sorted()
  }

  private func key(_ slug: String) -> String { "emulator.\(slug.lowercased())" }
}
