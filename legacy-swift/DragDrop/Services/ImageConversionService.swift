import AppKit
import Foundation

/// Converts image files using the macOS built-in `/usr/bin/sips` command-line tool.
final class ImageConversionService {
    static let shared = ImageConversionService()

    enum ConversionError: LocalizedError {
        case noValidInputFiles
        case sourceFileNotFound(URL)
        case sipsExecutionFailed(file: String, exitCode: Int32, stderr: String)
        case processLaunchFailed(Error)

        var errorDescription: String? {
            switch self {
            case .noValidInputFiles:
                return "No supported image files were provided for conversion."
            case .sourceFileNotFound(let url):
                return "Source file does not exist: \(url.path)"
            case .sipsExecutionFailed(let file, let code, let stderr):
                return "sips failed for \(file) (exit \(code)): \(stderr)"
            case .processLaunchFailed(let error):
                return "Failed to launch /usr/bin/sips: \(error.localizedDescription)"
            }
        }
    }

    private init() {}

    /// Converts one or more image files to the target format asynchronously on a background queue.
    func convertFiles(
        _ urls: [URL],
        to format: ImageFormat,
        completion: @escaping (Result<[URL], ConversionError>) -> Void
    ) {
        let validURLs = urls.filter { $0.isFileURL }
        guard !validURLs.isEmpty else {
            completion(.failure(.noValidInputFiles))
            return
        }

        DispatchQueue.global(qos: .userInitiated).async {
            var outputURLs: [URL] = []

            for sourceURL in validURLs {
                switch self.convertSingleFile(sourceURL, to: format) {
                case .success(let outputURL):
                    outputURLs.append(outputURL)
                case .failure(let error):
                    DispatchQueue.main.async {
                        completion(.failure(error))
                    }
                    return
                }
            }

            DispatchQueue.main.async {
                completion(.success(outputURLs))
            }
        }
    }

    /// Synchronously converts a single image file to the given `ImageFormat` using `/usr/bin/sips`.
    func convertSingleFile(_ sourceURL: URL, to format: ImageFormat) -> Result<URL, ConversionError> {
        let fileManager = FileManager.default
        guard fileManager.fileExists(atPath: sourceURL.path) else {
            return .failure(.sourceFileNotFound(sourceURL))
        }

        let destinationURL = uniqueDestinationURL(for: sourceURL, targetFormat: format)

        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/sips")
        process.arguments = [
            "-s", "format", format.sipsFormatName,
            sourceURL.path,
            "--out", destinationURL.path
        ]

        let stdoutPipe = Pipe()
        let stderrPipe = Pipe()
        process.standardOutput = stdoutPipe
        process.standardError = stderrPipe

        do {
            try process.run()
            process.waitUntilExit()
        } catch {
            return .failure(.processLaunchFailed(error))
        }

        let exitCode = process.terminationStatus
        if exitCode != 0 || !fileManager.fileExists(atPath: destinationURL.path) {
            let stderrData = stderrPipe.fileHandleForReading.readDataToEndOfFile()
            let stdoutData = stdoutPipe.fileHandleForReading.readDataToEndOfFile()
            let errorOutput = [
                String(data: stderrData, encoding: .utf8),
                String(data: stdoutData, encoding: .utf8)
            ]
            .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: " ")

            return .failure(
                .sipsExecutionFailed(
                    file: sourceURL.lastPathComponent,
                    exitCode: exitCode,
                    stderr: errorOutput.isEmpty ? "Unknown sips error" : errorOutput
                )
            )
        }

        return .success(destinationURL)
    }

    /// Generates an output file URL in the same directory as `sourceURL` with `targetFormat.fileExtension`.
    /// Avoids overwriting `sourceURL` or any pre-existing file at the target path.
    func uniqueDestinationURL(for sourceURL: URL, targetFormat: ImageFormat) -> URL {
        let directory = sourceURL.deletingLastPathComponent()
        let baseName = sourceURL.deletingPathExtension().lastPathComponent
        let ext = targetFormat.fileExtension
        let fileManager = FileManager.default

        let primaryCandidate = directory.appendingPathComponent("\(baseName).\(ext)")
        if primaryCandidate.standardizedFileURL != sourceURL.standardizedFileURL &&
            !fileManager.fileExists(atPath: primaryCandidate.path) {
            return primaryCandidate
        }

        var counter = 1
        while true {
            let suffix = counter == 1 ? "-converted" : "-converted-\(counter)"
            let candidate = directory.appendingPathComponent("\(baseName)\(suffix).\(ext)")
            if !fileManager.fileExists(atPath: candidate.path) {
                return candidate
            }
            counter += 1
        }
    }
}
