import AppKit
import Foundation

/// Converts Office documents using LibreOffice's headless `soffice` binary.
final class DocumentConversionService {
    static let shared = DocumentConversionService()

    static let sofficePath = "/opt/homebrew/bin/soffice"

    enum ConversionError: LocalizedError {
        case noValidInputFiles
        case sourceFileNotFound(URL)
        case sofficeNotInstalled(String)
        case unsupportedConversion(file: String, target: String)
        case sofficeExecutionFailed(file: String, exitCode: Int32, stderr: String)
        case processLaunchFailed(Error)

        var errorDescription: String? {
            switch self {
            case .noValidInputFiles:
                return "No supported document files were provided for conversion."
            case .sourceFileNotFound(let url):
                return "Source file does not exist: \(url.path)"
            case .sofficeNotInstalled(let path):
                return "LibreOffice (soffice) is not installed at \(path). Install it with `brew install --cask libreoffice`."
            case .unsupportedConversion(let file, let target):
                return "Cannot convert \(file) to \(target.uppercased())."
            case .sofficeExecutionFailed(let file, let code, let stderr):
                return "soffice failed for \(file) (exit \(code)): \(stderr)"
            case .processLaunchFailed(let error):
                return "Failed to launch \(DocumentConversionService.sofficePath): \(error.localizedDescription)"
            }
        }
    }

    private init() {}

    /// Converts documents to the target format on a background queue; completion is called on the main queue.
    func convertFiles(
        _ urls: [URL],
        to format: DocumentFormat,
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
                    DispatchQueue.main.async { completion(.failure(error)) }
                    return
                }
            }

            DispatchQueue.main.async { completion(.success(outputURLs)) }
        }
    }

    /// Synchronously converts one document via `soffice --headless --convert-to <ext> --outdir <dir> <input>`.
    func convertSingleFile(_ sourceURL: URL, to format: DocumentFormat) -> Result<URL, ConversionError> {
        let fileManager = FileManager.default
        guard fileManager.fileExists(atPath: sourceURL.path) else {
            return .failure(.sourceFileNotFound(sourceURL))
        }
        guard fileManager.isExecutableFile(atPath: Self.sofficePath) else {
            return .failure(.sofficeNotInstalled(Self.sofficePath))
        }
        guard let kind = DocumentFormat.kind(of: sourceURL),
              DocumentFormat.targets(for: kind).contains(format) else {
            return .failure(.unsupportedConversion(file: sourceURL.lastPathComponent, target: format.fileExtension))
        }

        // Per-run scratch dirs: output (so a same-format conversion never overwrites the source)
        // and a private LibreOffice profile (avoids lock conflicts between concurrent runs).
        let runID = UUID().uuidString
        let tmpRoot = URL(fileURLWithPath: "/tmp", isDirectory: true)
        let outDir = tmpRoot.appendingPathComponent("tangerine-out-\(runID)", isDirectory: true)
        let profileDir = tmpRoot.appendingPathComponent("tangerine-soffice-\(runID)", isDirectory: true)
        defer {
            try? fileManager.removeItem(at: outDir)
            try? fileManager.removeItem(at: profileDir)
        }
        do {
            try fileManager.createDirectory(at: outDir, withIntermediateDirectories: true)
        } catch {
            return .failure(.processLaunchFailed(error))
        }

        var convertTo = format.sofficeTarget
        var arguments = [
            "--headless",
            "-env:UserInstallation=file://\(profileDir.path)"
        ]
        if kind == .pdf {
            // PDFs open in Draw by default, which cannot export to docx; import as Writer text instead.
            arguments += ["--infilter=writer_pdf_import"]
            if format == .docx { convertTo = "docx:MS Word 2007 XML" }
        }
        arguments += ["--convert-to", convertTo, "--outdir", outDir.path, sourceURL.path]

        let process = Process()
        process.executableURL = URL(fileURLWithPath: Self.sofficePath)
        process.arguments = arguments

        let stdoutPipe = Pipe()
        let stderrPipe = Pipe()
        process.standardOutput = stdoutPipe
        process.standardError = stderrPipe

        var stdoutData = Data()
        var stderrData = Data()
        let group = DispatchGroup()
        do {
            try process.run()
        } catch {
            return .failure(.processLaunchFailed(error))
        }
        group.enter()
        DispatchQueue.global().async {
            stdoutData = stdoutPipe.fileHandleForReading.readDataToEndOfFile()
            group.leave()
        }
        group.enter()
        DispatchQueue.global().async {
            stderrData = stderrPipe.fileHandleForReading.readDataToEndOfFile()
            group.leave()
        }
        process.waitUntilExit()
        group.wait()

        let producedURL = outDir.appendingPathComponent(
            sourceURL.deletingPathExtension().lastPathComponent + "." + format.fileExtension
        )

        if process.terminationStatus != 0 || !fileManager.fileExists(atPath: producedURL.path) {
            let errorOutput = [
                String(data: stderrData, encoding: .utf8),
                String(data: stdoutData, encoding: .utf8)
            ]
            .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: " ")

            return .failure(.sofficeExecutionFailed(
                file: sourceURL.lastPathComponent,
                exitCode: process.terminationStatus,
                stderr: errorOutput.isEmpty ? "Unknown soffice error (no output produced)" : errorOutput
            ))
        }

        let destinationURL = uniqueDestinationURL(for: sourceURL, targetFormat: format)
        do {
            try fileManager.moveItem(at: producedURL, to: destinationURL)
        } catch {
            return .failure(.processLaunchFailed(error))
        }
        return .success(destinationURL)
    }

    /// Output URL next to the source, never overwriting the source or an existing file.
    func uniqueDestinationURL(for sourceURL: URL, targetFormat: DocumentFormat) -> URL {
        let directory = sourceURL.deletingLastPathComponent()
        let baseName = sourceURL.deletingPathExtension().lastPathComponent
        let ext = targetFormat.fileExtension
        let fileManager = FileManager.default

        let primary = directory.appendingPathComponent("\(baseName).\(ext)")
        if primary.standardizedFileURL != sourceURL.standardizedFileURL &&
            !fileManager.fileExists(atPath: primary.path) {
            return primary
        }

        var counter = 1
        while true {
            let suffix = counter == 1 ? "-converted" : "-converted-\(counter)"
            let candidate = directory.appendingPathComponent("\(baseName)\(suffix).\(ext)")
            if !fileManager.fileExists(atPath: candidate.path) { return candidate }
            counter += 1
        }
    }
}
