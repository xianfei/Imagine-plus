import CImagineFFI
import Foundation

enum RustBridgeError: LocalizedError {
    case invalidUTF8
    case emptyResponse
    case backend(String)

    var errorDescription: String? {
        switch self {
        case .invalidUTF8:
            return "Invalid UTF-8 string across FFI boundary"
        case .emptyResponse:
            return "Empty response from Rust engine"
        case .backend(let msg):
            return msg
        }
    }
}

private struct FfiEnvelope<T: Decodable>: Decodable {
    let ok: T?
    let err: String?
}

private struct OptimizePayload: Encodable {
    let image: ImageFile
    let options: OptimizeOptions
    let grid = true
    var thumbnail = false
}

private struct SaveFilesPayload: Encodable {
    let images: [ImageFile]
    let saveType: SaveType
    let dirname: String?
}

private struct SaveFilePayload: Encodable {
    let image: ImageFile
    let filePath: String
}

/// Stateless, thread-safe Swift facade over `libimagine_ffi.a`.
/// Blocking Rust codec work is dispatched onto a dedicated concurrent GCD queue
/// so it never starves Swift's cooperative thread pool or the UI thread.
enum RustBridge {
    private static let workerQueue = DispatchQueue(
        label: "com.imagine.plus.rust-worker",
        qos: .userInitiated,
        attributes: .concurrent
    )

    private static func runBlocking<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            workerQueue.async {
                do {
                    continuation.resume(returning: try work())
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    private static func decodeResponse<T: Decodable>(_ rawPtr: UnsafeMutablePointer<CChar>?) throws -> T {
        guard let rawPtr else { throw RustBridgeError.emptyResponse }
        defer { imagine_free_string(rawPtr) }

        let jsonString = String(cString: rawPtr)
        guard let data = jsonString.data(using: .utf8) else {
            throw RustBridgeError.invalidUTF8
        }

        let envelope = try JSONDecoder().decode(FfiEnvelope<T>.self, from: data)
        if let err = envelope.err {
            throw RustBridgeError.backend(err)
        }
        guard let value = envelope.ok else {
            throw RustBridgeError.emptyResponse
        }
        return value
    }

    static func clearMemoryCache() {
        imagine_clear_memory_cache()
    }

    static func cleanTmpDir() {
        imagine_clean_tmpdir()
    }

    static func importPaths(_ paths: [String]) async throws -> [ImageFile] {
        try await runBlocking {
            let payloadData = try JSONEncoder().encode(paths)
            guard let json = String(data: payloadData, encoding: .utf8) else {
                throw RustBridgeError.invalidUTF8
            }
            let ptr = json.withCString { imagine_import_paths($0) }
            return try decodeResponse(ptr)
        }
    }

    static func optimize(image: ImageFile, options: OptimizeOptions) async throws -> ImageFile {
        try await runBlocking {
            let payload = OptimizePayload(image: image, options: options)
            let payloadData = try JSONEncoder().encode(payload)
            guard let json = String(data: payloadData, encoding: .utf8) else {
                throw RustBridgeError.invalidUTF8
            }
            let ptr = json.withCString { imagine_optimize($0) }
            return try decodeResponse(ptr)
        }
    }

    static func sourcePreview(image: ImageFile, options: OptimizeOptions, thumbnail: Bool = false) async throws -> URL {
        try await runBlocking {
            let data = try JSONEncoder().encode(OptimizePayload(image: image, options: options, thumbnail: thumbnail))
            let json = String(decoding: data, as: UTF8.self)
            let path: String = try decodeResponse(json.withCString { imagine_source_preview($0) })
            return URL(fileURLWithPath: path)
        }
    }

    static func saveFiles(images: [ImageFile], saveType: SaveType, directory: URL? = nil) async throws -> [String] {
        try await runBlocking {
            let payload = SaveFilesPayload(images: images, saveType: saveType, dirname: directory?.path)
            let payloadData = try JSONEncoder().encode(payload)
            guard let json = String(data: payloadData, encoding: .utf8) else {
                throw RustBridgeError.invalidUTF8
            }
            let ptr = json.withCString { imagine_save_files($0) }
            return try decodeResponse(ptr)
        }
    }

    static func saveFile(image: ImageFile, destination: URL) async throws {
        let _: Bool = try await runBlocking {
            let payload = SaveFilePayload(image: image, filePath: destination.path)
            let payloadData = try JSONEncoder().encode(payload)
            guard let json = String(data: payloadData, encoding: .utf8) else {
                throw RustBridgeError.invalidUTF8
            }
            let ptr = json.withCString { imagine_save_file($0) }
            return try decodeResponse(ptr)
        }
    }

    static func suggestedFilename(originalName: String, targetExt: SupportedExt) -> String {
        let ptr = originalName.withCString { namePtr in
            targetExt.rawValue.withCString { extPtr in
                imagine_reext(namePtr, extPtr)
            }
        }
        if let result: String = try? decodeResponse(ptr) {
            return URL(fileURLWithPath: result).lastPathComponent
        }
        return URL(fileURLWithPath: originalName).deletingPathExtension().lastPathComponent + ".\(targetExt.rawValue)"
    }
}
