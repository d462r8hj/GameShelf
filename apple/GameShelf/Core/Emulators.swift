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

  @Published private(set) var installed: [InstalledCore] = []
  @Published private var revision = 0
  /// Names of cores being downloaded right now (macOS).
  @Published private(set) var downloading: Set<String> = []

  private init() { scan() }

  /// Finds the cores: embedded frameworks on iOS, downloaded libraries on the Mac.
  func scan() {
    let catalog = coreCatalog()
    var result: [InstalledCore] = []
    #if os(macOS)
      for descriptor in catalog {
        let path = Self.coresFolder.appendingPathComponent(coreFileName(name: descriptor.name, target: .macosArm64)).path
        if FileManager.default.fileExists(atPath: path) {
          result.append(InstalledCore(descriptor: descriptor, path: path))
        }
      }
    #endif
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

  #if os(macOS)
    /// Downloaded cores, shared with the desktop app: ~/Library/Application Support/GameShelf/cores.
    static let coresFolder = Paths.data.appendingPathComponent("cores", isDirectory: true)

    /// Cores the Mac can run (software rendering, up to the heavy tier).
    var available: [CoreDescriptor] {
      coresForDevice(target: .macosArm64, maxTier: .heavy)
    }

    func isInstalled(_ name: String) -> Bool { installed.contains { $0.descriptor.name == name } }

    /// Downloads a core from the libretro buildbot and unpacks it into the cores folder.
    func download(_ name: String) async throws {
      guard !downloading.contains(name) else { return }
      downloading.insert(name)
      defer { downloading.remove(name) }
      guard let url = URL(string: coreDownloadUrl(name: name, target: .macosArm64)) else { return }
      let (zip, response) = try await URLSession.shared.download(from: url)
      guard (response as? HTTPURLResponse)?.statusCode == 200 else {
        throw CoreError.Invalid(detail: "Core \(name) nicht gefunden")
      }
      let folder = Self.coresFolder
      try await Task.detached {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let unzip = Process()
        unzip.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
        unzip.arguments = ["-x", "-k", zip.path, folder.path]
        try unzip.run()
        unzip.waitUntilExit()
        try? FileManager.default.removeItem(at: zip)
        guard unzip.terminationStatus == 0 else { throw CoreError.Invalid(detail: "Core \(name) nicht entpackt") }
      }.value
      scan()
    }

    /// The first catalog core for a game's platform that is not downloaded yet.
    func suggestedDownload(for game: Game) -> CoreDescriptor? {
      guard !game.multiFile else { return nil }
      let slug = game.platformSlug.lowercased()
      return available.first { $0.platforms.contains(slug) && !isInstalled($0.name) }
    }
  #endif

  private func key(_ slug: String) -> String { "emulator.\(slug.lowercased())" }
}
