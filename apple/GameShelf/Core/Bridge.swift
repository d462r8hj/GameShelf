import Foundation
import GameShelfCore
import Security

/// URLSession behind the Rust core's `HttpTransport`. The core calls it from a
/// background thread and waits, so the call blocks on a semaphore.
final class URLSessionTransport: HttpTransport, @unchecked Sendable {
  static let shared = URLSessionTransport()

  private let session: URLSession = {
    let config = URLSessionConfiguration.default
    config.timeoutIntervalForRequest = 30
    config.httpCookieStorage = nil
    config.httpShouldSetCookies = false
    config.requestCachePolicy = .reloadIgnoringLocalCacheData
    return URLSession(configuration: config)
  }()

  func send(request: HttpRequest) throws -> HttpResponse {
    guard let url = URL(string: request.url) else {
      throw CoreError.Invalid(detail: request.url)
    }
    var urlRequest = URLRequest(url: url)
    urlRequest.httpMethod = request.method
    urlRequest.httpBody = request.body
    for header in request.headers {
      urlRequest.setValue(header.value, forHTTPHeaderField: header.name)
    }
    let semaphore = DispatchSemaphore(value: 0)
    var result: Result<HttpResponse, Error> = .failure(CoreError.Network(detail: "no answer"))
    let task = session.dataTask(with: urlRequest) { data, response, error in
      defer { semaphore.signal() }
      if let error {
        result = .failure(CoreError.Network(detail: describe(error)))
        return
      }
      guard let http = response as? HTTPURLResponse else {
        result = .failure(CoreError.Network(detail: "no HTTP response"))
        return
      }
      let headers = http.allHeaderFields.compactMap { key, value -> HttpHeader? in
        guard let name = key as? String else { return nil }
        return HttpHeader(name: name, value: "\(value)")
      }
      result = .success(
        HttpResponse(
          status: UInt16(http.statusCode), url: http.url?.absoluteString ?? request.url,
          headers: headers, body: data ?? Data()))
    }
    task.resume()
    semaphore.wait()
    return try result.get()
  }
}

/// Runs a blocking core call off the main thread.
func offMain<T>(_ work: @escaping () throws -> T) async throws -> T {
  try await withCheckedThrowingContinuation { continuation in
    DispatchQueue.global(qos: .userInitiated).async {
      continuation.resume(with: Result { try work() })
    }
  }
}

enum Keychain {
  private static let service = "de.raphaelhenkel.gameshelf"

  static func read(_ account: String) -> String? {
    let query: [String: Any] = [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: service,
      kSecAttrAccount as String: account,
      kSecReturnData as String: true,
      kSecMatchLimit as String: kSecMatchLimitOne,
    ]
    var result: AnyObject?
    guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data else { return nil }
    return String(data: data, encoding: .utf8)
  }

  static func write(_ value: String?, account: String) {
    let base: [String: Any] = [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: service,
      kSecAttrAccount as String: account,
    ]
    SecItemDelete(base as CFDictionary)
    guard let value else { return }
    var attributes = base
    attributes[kSecValueData as String] = Data(value.utf8)
    attributes[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
    SecItemAdd(attributes as CFDictionary, nil)
  }
}

enum Paths {
  /// The Documents folder, visible in the Files app: saves can be copied out and
  /// BIOS files dropped into "system".
  /// On the Mac: ~/Library/Application Support/GameShelf, shared with the desktop app.
  static let data: URL = {
    #if os(macOS)
      let url = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("GameShelf", isDirectory: true)
    #else
      let url = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
    #endif
    try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
  }()
}

/// A message for the user: German texts for core errors, the system's for the rest.
func describe(_ error: Error) -> String {
  (error as? CoreError)?.message ?? error.localizedDescription
}

extension CoreError {
  var message: String {
    switch self {
    case .Network(let detail): return "Server nicht erreichbar (\(detail))."
    case .Unauthorized: return "Anmeldung fehlgeschlagen. Bitte Benutzername und Passwort prüfen."
    case .Forbidden: return "Keine Berechtigung."
    case .NotFound(let path): return "Nicht gefunden (\(path))."
    case .Server(let status): return "Serverfehler (\(status))."
    case .UnexpectedStatus(let status): return "Unerwartete Antwort des Servers (\(status))."
    case .Parse(let detail): return "Antwort des Servers nicht lesbar (\(detail))."
    case .Invalid(let detail): return "Ungültig: \(detail)"
    case .Io(let detail): return "Dateifehler: \(detail)"
    case .Emulator(let detail): return "Emulator: \(detail)"
    case .UnsupportedSystem: return "Dieses System kann GameShelf noch nicht abspielen."
    }
  }
}

extension Game: @retroactive Identifiable {}
extension Platform: @retroactive Identifiable {}
extension Achievement: @retroactive Identifiable {}
extension Shelf: @retroactive Identifiable {}
extension ServerConfig: @retroactive Identifiable {
  var displayName: String { serverDisplayName(server: self) }
}

extension Game {
  var fileExtension: String { (fileName as NSString).pathExtension.lowercased() }
  var coverURL: URL? { coverUrl.flatMap(URL.init(string:)) }
}

enum Formatting {
  static func bytes(_ value: UInt64) -> String {
    ByteCountFormatter.string(fromByteCount: Int64(value), countStyle: .file)
  }

  static func playTime(_ seconds: UInt64) -> String {
    let formatter = DateComponentsFormatter()
    formatter.allowedUnits = seconds >= 3600 ? [.hour, .minute] : [.minute]
    formatter.unitsStyle = .abbreviated
    return formatter.string(from: TimeInterval(max(seconds, 60))) ?? ""
  }

  static func relative(_ millis: Int64) -> String {
    let formatter = RelativeDateTimeFormatter()
    formatter.unitsStyle = .short
    return formatter.localizedString(for: Date(timeIntervalSince1970: TimeInterval(millis) / 1000), relativeTo: Date())
  }
}
