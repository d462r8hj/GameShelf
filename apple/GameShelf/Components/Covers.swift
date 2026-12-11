import GameShelfCore
import ImageIO
import SwiftUI

#if os(iOS)
  import UIKit
  typealias PlatformImage = UIImage
  extension Image {
    init(platformImage: PlatformImage) { self.init(uiImage: platformImage) }
  }
  extension PlatformImage {
    convenience init(cgImageScaled image: CGImage) { self.init(cgImage: image) }
  }
#else
  import AppKit
  typealias PlatformImage = NSImage
  extension Image {
    init(platformImage: PlatformImage) { self.init(nsImage: platformImage) }
  }
  extension PlatformImage {
    convenience init(cgImageScaled image: CGImage) {
      self.init(cgImage: image, size: NSSize(width: image.width, height: image.height))
    }
  }
#endif

/// Loads and caches images (covers, badges, logos) with the server's auth headers.
@MainActor
final class ImageLoader {
  static let shared = ImageLoader()

  private let cache = NSCache<NSString, PlatformImage>()
  private var inflight: [String: Task<PlatformImage?, Never>] = [:]
  private let session: URLSession

  private init() {
    let folder = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("Covers", isDirectory: true)
    let config = URLSessionConfiguration.default
    config.urlCache = URLCache(memoryCapacity: 8 * 1024 * 1024, diskCapacity: 200 * 1024 * 1024, directory: folder)
    config.requestCachePolicy = .returnCacheDataElseLoad
    config.timeoutIntervalForRequest = 30
    session = URLSession(configuration: config)
    cache.countLimit = 150
  }

  func cached(_ url: URL, maxPixel: CGFloat) -> PlatformImage? {
    cache.object(forKey: "\(Int(maxPixel))|\(url.absoluteString)" as NSString)
  }

  func image(for url: URL, maxPixel: CGFloat = 400) async -> PlatformImage? {
    let key = "\(Int(maxPixel))|\(url.absoluteString)"
    if let image = cache.object(forKey: key as NSString) { return image }
    if let task = inflight[key] { return await task.value }
    let headers = Servers.shared.headers(for: url)
    let session = session
    let task = Task<PlatformImage?, Never> {
      var request = URLRequest(url: url)
      headers.forEach { request.setValue($1, forHTTPHeaderField: $0) }
      guard let (data, response) = try? await session.data(for: request),
        let status = (response as? HTTPURLResponse)?.statusCode, (200..<300).contains(status)
      else { return nil }
      return await Task.detached { ImageLoader.downsample(data, maxPixel: maxPixel) }.value
    }
    inflight[key] = task
    let image = await task.value
    inflight[key] = nil
    if let image { cache.setObject(image, forKey: key as NSString) }
    return image
  }

  /// Decodes at the needed size only: the iPod touch has 2 GB of memory.
  nonisolated static func downsample(_ data: Data, maxPixel: CGFloat) -> PlatformImage? {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
    let options: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceThumbnailMaxPixelSize: maxPixel,
    ]
    guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else {
      return PlatformImage(data: data)
    }
    return PlatformImage(cgImageScaled: image)
  }
}

struct RemoteImage<Placeholder: View>: View {
  let url: URL?
  var maxPixel: CGFloat = 400
  @ViewBuilder let placeholder: () -> Placeholder
  @State private var image: PlatformImage?

  var body: some View {
    Group {
      if let image {
        Image(platformImage: image).resizable().interpolation(.medium)
      } else {
        placeholder()
      }
    }
    .task(id: url) {
      guard let url else { return }
      if let cached = ImageLoader.shared.cached(url, maxPixel: maxPixel) {
        image = cached
        return
      }
      image = await ImageLoader.shared.image(for: url, maxPixel: maxPixel)
    }
  }
}

/// A game's box art, or a tile with the title when there is none.
struct GameCover: View {
  let game: Game
  var width: CGFloat = 110
  var cornerRadius: CGFloat = 8

  var body: some View {
    RemoteImage(url: game.coverURL, maxPixel: width * 3) {
      ZStack {
        LinearGradient(
          colors: [Color(hue: hue, saturation: 0.45, brightness: 0.55), Color(hue: hue, saturation: 0.55, brightness: 0.3)],
          startPoint: .topLeading, endPoint: .bottomTrailing)
        VStack(spacing: 6) {
          Image(systemName: "gamecontroller.fill").font(.system(size: width * 0.22))
          Text(game.title).font(.caption2.weight(.semibold)).multilineTextAlignment(.center).lineLimit(3)
        }
        .foregroundColor(.white.opacity(0.9))
        .padding(8)
      }
    }
    .aspectRatio(3 / 4, contentMode: .fill)
    .frame(width: width, height: width * 4 / 3)
    .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
    .shadow(color: .black.opacity(0.18), radius: 4, y: 2)
  }

  private var hue: Double {
    Double(abs(game.title.hashValue % 360)) / 360
  }
}

struct EmptyStateView: View {
  let symbol: String
  let title: String
  var message: String?

  var body: some View {
    VStack(spacing: 10) {
      Image(systemName: symbol).font(.system(size: 44)).foregroundColor(.secondary)
      Text(title).font(.headline)
      if let message {
        Text(message).font(.subheadline).foregroundColor(.secondary).multilineTextAlignment(.center)
      }
    }
    .padding(32)
    .frame(maxWidth: .infinity)
  }
}
