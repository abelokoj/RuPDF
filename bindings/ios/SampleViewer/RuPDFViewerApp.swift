import CoreGraphics
import Foundation
import RuPDF
import SwiftUI
import UniformTypeIdentifiers

#if os(iOS)
import UIKit
#elseif os(macOS)
import AppKit
#endif

/// Starter SwiftUI document viewer targeting both iOS and macOS on top of `RuPDF.xcframework`.
///
/// Demonstrates `RuPDFContext`, `RuPDFDocument`, `RuPDFPage`, `RuPDFPixmap`, password unlock,
/// off-main-thread rasterization into `CGImage`, full-document text search, extracted text copy,
/// metadata inspection, and PNG export.
@main
struct RuPDFViewerApp: App {
    var body: some Scene {
        WindowGroup {
            RuPDFViewerRootView()
        }
    }
}

// MARK: - Models

struct DocumentSummary: Sendable {
    let fileName: String
    let pageCount: Int
    let title: String?
    let author: String?
    let subject: String?
    let creator: String?
}

struct PageSearchMatch: Identifiable, Sendable {
    let id: Int
    let pageIndex: Int
    let snippet: String
}

enum ViewerError: LocalizedError {
    case imageCreationFailed

    var errorDescription: String? {
        switch self {
        case .imageCreationFailed:
            return "Failed to build CGImage from rendered pixmap."
        }
    }
}

struct RenderedPageImage: Sendable {
    let pageIndex: Int
    let cgImage: CGImage
    let bounds: RuPDFRect
}

struct PngExportDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.png] }
    var pngData: Data

    init(pngData: Data = Data()) {
        self.pngData = pngData
    }

    init(configuration: ReadConfiguration) throws {
        self.pngData = configuration.file.regularFileContents ?? Data()
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: pngData)
    }
}

// MARK: - Background Rendering Actor

actor RuPDFRenderEngine {
    private var context: RuPDFContext?
    private var document: RuPDFDocument?
    private var fileName: String = ""
    private var imageCache: [String: RenderedPageImage] = [:]
    private let maxCachedPages = 16

    enum OpenStatus: Sendable {
        case opened(DocumentSummary)
        case needsPassword
        case wrongPassword
    }

    func open(data: Data, fileName: String, password: String? = nil) throws -> OpenStatus {
        let ctx = try context ?? {
            let created = try RuPDFContext()
            created.maxBitmapBytes = 128 * 1024 * 1024
            return created
        }()
        context = ctx

        let doc = try RuPDFDocument.open(data: data, hint: fileName, context: ctx)
        if doc.needsPassword {
            guard let password else {
                return .needsPassword
            }
            let ok = try doc.authenticate(password: password)
            if !ok {
                return .wrongPassword
            }
        }

        self.document = doc
        self.fileName = fileName
        self.imageCache.removeAll()

        let summary = DocumentSummary(
            fileName: fileName,
            pageCount: try doc.pageCount,
            title: try doc.metadata("title"),
            author: try doc.metadata("author"),
            subject: try doc.metadata("subject"),
            creator: try doc.metadata("creator")
        )
        return .opened(summary)
    }

    func renderPage(index: Int, dpi: Float) throws -> RenderedPageImage? {
        guard let doc = document else { return nil }
        let roundedDpi = Int(dpi.rounded())
        let cacheKey = "\(index)@\(roundedDpi)"
        if let cached = imageCache[cacheKey] {
            return cached
        }

        let page = try doc.page(at: index)
        let pixmap = try page.render(dpi: dpi, alpha: true)
        guard let cgImage = makeCGImage(from: pixmap) else {
            throw ViewerError.imageCreationFailed
        }

        if imageCache.count >= maxCachedPages {
            imageCache.removeAll(keepingCapacity: true)
        }
        let result = RenderedPageImage(pageIndex: index, cgImage: cgImage, bounds: page.bounds)
        imageCache[cacheKey] = result
        return result
    }

    func extractText(pageIndex: Int, format: String = "text") throws -> String {
        guard let doc = document else { return "" }
        let page = try doc.page(at: pageIndex)
        return try page.extractText(format: format)
    }

    func exportPng(pageIndex: Int, dpi: Float = 150.0) throws -> Data {
        guard let doc = document else { return Data() }
        let page = try doc.page(at: pageIndex)
        let pixmap = try page.render(dpi: dpi, alpha: false)
        return try pixmap.encodePng()
    }

    func search(query: String) throws -> [PageSearchMatch] {
        guard let doc = document else { return [] }
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return [] }

        let total = try doc.pageCount
        var matches: [PageSearchMatch] = []
        for idx in 0..<total {
            let page = try doc.page(at: idx)
            let text = try page.extractText(format: "text")
            if let range = text.range(of: trimmed, options: [.caseInsensitive, .diacriticInsensitive]) {
                let start = text.index(range.lowerBound, offsetBy: -32, limitedBy: text.startIndex) ?? text.startIndex
                let end = text.index(range.upperBound, offsetBy: 48, limitedBy: text.endIndex) ?? text.endIndex
                let snippet = text[start..<end]
                    .replacingOccurrences(of: "\n", with: " ")
                    .trimmingCharacters(in: .whitespaces)
                matches.append(PageSearchMatch(id: idx, pageIndex: idx, snippet: snippet))
            }
        }
        return matches
    }

    private func makeCGImage(from pixmap: RuPDFPixmap) -> CGImage? {
        let width = pixmap.width
        let height = pixmap.height
        let stride = pixmap.stride
        guard width > 0, height > 0, stride > 0 else { return nil }

        let sampleData = pixmap.samples()
        guard let provider = CGDataProvider(data: sampleData as CFData) else {
            return nil
        }

        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let bitmapInfo: CGBitmapInfo = pixmap.hasAlpha
            ? CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue)
            : CGBitmapInfo(rawValue: CGImageAlphaInfo.none.rawValue)

        return CGImage(
            width: width,
            height: height,
            bitsPerComponent: 8,
            bitsPerPixel: pixmap.components * 8,
            bytesPerRow: stride,
            space: colorSpace,
            bitmapInfo: bitmapInfo,
            provider: provider,
            decode: nil,
            shouldInterpolate: true,
            intent: .defaultIntent
        )
    }
}

// MARK: - View Model

@MainActor
final class RuPDFViewerModel: ObservableObject {
    @Published var summary: DocumentSummary?
    @Published var currentPage: Int = 0
    @Published var zoom: Double = 1.0
    @Published var renderedPage: RenderedPageImage?
    @Published var isLoading: Bool = false
    @Published var errorMessage: String?

    @Published var needsPassword: Bool = false
    @Published var passwordPromptError: String?
    @Published var searchQuery: String = ""
    @Published var searchMatches: [PageSearchMatch] = []
    @Published var extractedText: String = ""
    @Published var exportPngDoc: PngExportDocument?
    @Published var isExportingPng: Bool = false

    private let engine = RuPDFRenderEngine()
    private var pendingData: Data?
    private var pendingFileName: String = ""
    private var renderTask: Task<Void, Never>?

    func openFile(at url: URL) {
        let accessed = url.startAccessingSecurityScopedResource()
        defer {
            if accessed {
                url.stopAccessingSecurityScopedResource()
            }
        }

        do {
            let data = try Data(contentsOf: url)
            openBytes(data, fileName: url.lastPathComponent, password: nil)
        } catch {
            errorMessage = "Could not read \(url.lastPathComponent): \(error.localizedDescription)"
        }
    }

    func submitPassword(_ password: String) {
        guard let data = pendingData else { return }
        openBytes(data, fileName: pendingFileName, password: password)
    }

    func cancelPasswordPrompt() {
        pendingData = nil
        pendingFileName = ""
        passwordPromptError = nil
        needsPassword = false
    }

    private func openBytes(_ data: Data, fileName: String, password: String?) {
        isLoading = true
        errorMessage = nil
        Task {
            do {
                let status = try await engine.open(data: data, fileName: fileName, password: password)
                switch status {
                case .opened(let docSummary):
                    pendingData = nil
                    needsPassword = false
                    passwordPromptError = nil
                    summary = docSummary
                    currentPage = 0
                    zoom = 1.0
                    searchQuery = ""
                    searchMatches = []
                    extractedText = ""
                    refreshCurrentPage()
                case .needsPassword:
                    pendingData = data
                    pendingFileName = fileName
                    passwordPromptError = nil
                    needsPassword = true
                    isLoading = false
                case .wrongPassword:
                    passwordPromptError = "Incorrect password. Try again."
                    needsPassword = true
                    isLoading = false
                }
            } catch {
                errorMessage = error.localizedDescription
                isLoading = false
            }
        }
    }

    func goToPage(_ index: Int) {
        guard let count = summary?.pageCount, count > 0 else { return }
        let clamped = max(0, min(count - 1, index))
        if clamped != currentPage || renderedPage == nil {
            currentPage = clamped
            refreshCurrentPage()
        }
    }

    func adjustZoom(by factor: Double) {
        zoom = max(0.5, min(3.0, (zoom * factor * 100).rounded() / 100))
        refreshCurrentPage()
    }

    func resetZoom() {
        zoom = 1.0
        refreshCurrentPage()
    }

    func refreshCurrentPage() {
        guard summary != nil else { return }
        let pageIndex = currentPage
        let targetDpi = Float(144.0 * zoom)

        renderTask?.cancel()
        isLoading = true
        renderTask = Task {
            do {
                let image = try await engine.renderPage(index: pageIndex, dpi: targetDpi)
                if Task.isCancelled { return }
                renderedPage = image
                isLoading = false
            } catch {
                if !Task.isCancelled {
                    errorMessage = error.localizedDescription
                    isLoading = false
                }
            }
        }
    }

    func runSearch() {
        let query = searchQuery
        Task {
            do {
                searchMatches = try await engine.search(query: query)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    func loadExtractedText() {
        let pageIndex = currentPage
        Task {
            do {
                extractedText = try await engine.extractText(pageIndex: pageIndex, format: "text")
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    func preparePngExport() {
        let pageIndex = currentPage
        Task {
            do {
                let png = try await engine.exportPng(pageIndex: pageIndex, dpi: 150.0)
                exportPngDoc = PngExportDocument(pngData: png)
                isExportingPng = true
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}

// MARK: - SwiftUI Views

struct RuPDFViewerRootView: View {
    @StateObject private var model = RuPDFViewerModel()
    @State private var showFileImporter = false
    @State private var showSearchSheet = false
    @State private var showInspectorSheet = false
    @State private var passwordInput = ""

    private let supportedTypes: [UTType] = [.pdf, .svg, .image, .plainText, .html, .data]

    var body: some View {
        NavigationStack {
            Group {
                if let summary = model.summary {
                    documentStage(summary: summary)
                } else {
                    emptyStateView
                }
            }
            .navigationTitle(model.summary?.fileName ?? "RuPDF Viewer")
            .toolbar {
                ToolbarItemGroup(placement: .automatic) {
                    Button("Open", systemImage: "folder") {
                        showFileImporter = true
                    }
                    if model.summary != nil {
                        Button("Search", systemImage: "magnifyingglass") {
                            showSearchSheet = true
                        }
                        Button("Inspector", systemImage: "info.circle") {
                            model.loadExtractedText()
                            showInspectorSheet = true
                        }
                        Button("Export PNG", systemImage: "square.and.arrow.up") {
                            model.preparePngExport()
                        }
                    }
                }
            }
        }
        .fileImporter(
            isPresented: $showFileImporter,
            allowedContentTypes: supportedTypes,
            allowsMultipleSelection: false
        ) { result in
            switch result {
            case .success(let urls):
                if let first = urls.first {
                    model.openFile(at: first)
                }
            case .failure(let error):
                model.errorMessage = error.localizedDescription
            }
        }
        .fileExporter(
            isPresented: $model.isExportingPng,
            document: model.exportPngDoc ?? PngExportDocument(),
            contentType: .png,
            defaultFilename: "rupdf-page-\(model.currentPage + 1).png"
        ) { result in
            if case .failure(let error) = result {
                model.errorMessage = error.localizedDescription
            }
        }
        .alert("Encrypted Document", isPresented: $model.needsPassword) {
            SecureField("Password", text: $passwordInput)
            Button("Unlock") {
                let candidate = passwordInput
                passwordInput = ""
                model.submitPassword(candidate)
            }
            Button("Cancel", role: .cancel) {
                passwordInput = ""
                model.cancelPasswordPrompt()
            }
        } message: {
            Text(model.passwordPromptError ?? "Enter the password to unlock this document.")
        }
        .alert("Error", isPresented: Binding(
            get: { model.errorMessage != nil },
            set: { if !$0 { model.errorMessage = nil } }
        )) {
            Button("OK", role: .cancel) { model.errorMessage = nil }
        } message: {
            Text(model.errorMessage ?? "")
        }
        .sheet(isPresented: $showSearchSheet) {
            searchSheet
        }
        .sheet(isPresented: $showInspectorSheet) {
            inspectorSheet
        }
    }

    private var emptyStateView: some View {
        VStack(spacing: 16) {
            Image(systemName: "doc.text.magnifyingglass")
                .font(.system(size: 48))
                .foregroundStyle(.secondary)
            Text("Open a document with RuPDF")
                .font(.title2.weight(.semibold))
            Text("Pure-Rust rendering for PDF, EPUB, XPS, CBZ, SVG, HTML, and Office files (RuPDF \(RuPDF.version)).")
                .font(.callout)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 360)
            Button("Choose Document") {
                showFileImporter = true
            }
            .buttonStyle(.borderedProminent)
        }
        .padding(32)
    }

    private func documentStage(summary: DocumentSummary) -> some View {
        VStack(spacing: 0) {
            ScrollView([.horizontal, .vertical]) {
                ZStack {
                    if let page = model.renderedPage {
                        platformImage(from: page.cgImage)
                            .resizable()
                            .interpolation(.high)
                            .aspectRatio(contentMode: .fit)
                            .frame(
                                width: CGFloat(page.bounds.width) * model.zoom,
                                height: CGFloat(page.bounds.height) * model.zoom
                            )
                            .background(Color.white)
                            .shadow(color: Color.black.opacity(0.18), radius: 8, y: 2)
                            .padding(20)
                    } else {
                        ProgressView("Rendering page…")
                            .padding(48)
                    }

                    if model.isLoading {
                        ProgressView()
                            .padding(10)
                            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8))
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }

            Divider()

            HStack(spacing: 12) {
                Button {
                    model.goToPage(model.currentPage - 1)
                } label: {
                    Image(systemName: "chevron.left")
                }
                .disabled(model.currentPage <= 0)

                Text("Page \(model.currentPage + 1) of \(summary.pageCount)")
                    .monospacedDigit()
                    .font(.callout)

                Button {
                    model.goToPage(model.currentPage + 1)
                } label: {
                    Image(systemName: "chevron.right")
                }
                .disabled(model.currentPage >= summary.pageCount - 1)

                Spacer()

                Button {
                    model.adjustZoom(by: 0.8)
                } label: {
                    Image(systemName: "minus.magnifyingglass")
                }

                Button("\(Int((model.zoom * 100).rounded()))%") {
                    model.resetZoom()
                }
                .monospacedDigit()
                .font(.callout)

                Button {
                    model.adjustZoom(by: 1.25)
                } label: {
                    Image(systemName: "plus.magnifyingglass")
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .background(.bar)
        }
    }

    private var searchSheet: some View {
        NavigationStack {
            VStack(spacing: 12) {
                HStack {
                    TextField("Find text across pages", text: $model.searchQuery)
                        .textFieldStyle(.roundedBorder)
                        .onSubmit { model.runSearch() }
                    Button("Find") {
                        model.runSearch()
                    }
                    .buttonStyle(.borderedProminent)
                }
                .padding(.horizontal)

                List(model.searchMatches) { match in
                    Button {
                        model.goToPage(match.pageIndex)
                        showSearchSheet = false
                    } label: {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Page \(match.pageIndex + 1)")
                                .font(.headline)
                            Text(match.snippet)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(2)
                        }
                    }
                }
            }
            .navigationTitle("Search")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { showSearchSheet = false }
                }
            }
        }
        .frame(minWidth: 340, minHeight: 380)
    }

    private var inspectorSheet: some View {
        NavigationStack {
            List {
                if let summary = model.summary {
                    Section("Metadata") {
                        LabeledContent("File", value: summary.fileName)
                        LabeledContent("Pages", value: "\(summary.pageCount)")
                        if let title = summary.title, !title.isEmpty {
                            LabeledContent("Title", value: title)
                        }
                        if let author = summary.author, !author.isEmpty {
                            LabeledContent("Author", value: author)
                        }
                        if let subject = summary.subject, !subject.isEmpty {
                            LabeledContent("Subject", value: subject)
                        }
                        if let creator = summary.creator, !creator.isEmpty {
                            LabeledContent("Creator", value: creator)
                        }
                        LabeledContent("Engine", value: "RuPDF \(RuPDF.version)")
                    }
                }

                Section("Page \(model.currentPage + 1) Text") {
                    if model.extractedText.isEmpty {
                        Text("No selectable text on this page.")
                            .foregroundStyle(.secondary)
                    } else {
                        Button("Copy Text") {
                            copyToClipboard(model.extractedText)
                        }
                        Text(model.extractedText)
                            .font(.system(.caption, design: .monospaced))
                            .textSelection(.enabled)
                    }
                }
            }
            .navigationTitle("Inspector")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { showInspectorSheet = false }
                }
            }
        }
        .frame(minWidth: 360, minHeight: 420)
    }

    private func platformImage(from cgImage: CGImage) -> Image {
        #if os(iOS)
        return Image(uiImage: UIImage(cgImage: cgImage))
        #elseif os(macOS)
        return Image(nsImage: NSImage(cgImage: cgImage, size: NSSize(width: cgImage.width, height: cgImage.height)))
        #endif
    }

    private func copyToClipboard(_ text: String) {
        #if os(iOS)
        UIPasteboard.general.string = text
        #elseif os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #endif
    }
}
