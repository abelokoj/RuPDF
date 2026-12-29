import Foundation
import CRuPDF

/// Top-level namespace for library metadata.
public enum RuPDF {
    /// Semantic version string reported by the underlying native RuPDF library.
    public static var version: String {
        guard let ptr = rupdf_version() else {
            return ""
        }
        return String(cString: ptr)
    }
}

/// Axis-aligned rectangle in page coordinate points (origin at top-left, y downward).
public struct RuPDFRect: Equatable, Hashable, Sendable {
    public let x0: Float
    public let y0: Float
    public let x1: Float
    public let y1: Float

    public init(x0: Float, y0: Float, x1: Float, y1: Float) {
        self.x0 = x0
        self.y0 = y0
        self.x1 = x1
        self.y1 = y1
    }

    public init(_ raw: rupdf_rect) {
        self.x0 = raw.x0
        self.y0 = raw.y0
        self.x1 = raw.x1
        self.y1 = raw.y1
    }

    public var width: Float {
        x1 > x0 ? x1 - x0 : 0
    }

    public var height: Float {
        y1 > y0 ? y1 - y0 : 0
    }

    public var isEmpty: Bool {
        !(x1 > x0 && y1 > y0)
    }
}

/// Error returned by RuPDF native API calls.
public struct RuPDFError: Error, LocalizedError, CustomStringConvertible, Equatable {
    public let code: rupdf_error_code
    public let message: String

    public init(code: rupdf_error_code, message: String) {
        self.code = code
        self.message = message
    }

    internal init(taking err: OpaquePointer?, fallbackCode: rupdf_error_code = RUPDF_ERR_OTHER) {
        defer {
            if let err {
                rupdf_error_free(err)
            }
        }
        if let err {
            let errCode = rupdf_error_get_code(err)
            self.code = errCode == RUPDF_ERR_OK ? fallbackCode : errCode
            if let cMsg = rupdf_error_message(err), cMsg.pointee != 0 {
                self.message = String(cString: cMsg)
            } else {
                self.message = "RuPDF error (\(self.code.rawValue))"
            }
        } else {
            let lastCode = rupdf_last_error_code()
            self.code = lastCode != RUPDF_ERR_OK ? lastCode : fallbackCode
            if let cMsg = rupdf_last_error_message(), cMsg.pointee != 0 {
                self.message = String(cString: cMsg)
            } else {
                self.message = "RuPDF error (\(self.code.rawValue))"
            }
        }
    }

    public var errorDescription: String? {
        message
    }

    public var description: String {
        "RuPDFError(\(code.rawValue)): \(message)"
    }
}

/// Configurable execution context controlling resource limits when opening documents.
public final class RuPDFContext {
    internal let rawPointer: OpaquePointer

    public init() throws {
        guard let ptr = rupdf_context_new() else {
            throw RuPDFError(code: RUPDF_ERR_OTHER, message: "Failed to create RuPDF context")
        }
        self.rawPointer = ptr
    }

    deinit {
        rupdf_context_free(rawPointer)
    }

    /// Maximum allowed decoded bitmap allocation in bytes.
    public var maxBitmapBytes: Int {
        get {
            rupdf_context_max_bitmap(rawPointer)
        }
        set {
            precondition(newValue >= 0, "maxBitmapBytes must be non-negative")
            rupdf_context_set_max_bitmap(rawPointer, newValue)
        }
    }

    /// Sets the maximum decoded stream size in bytes.
    public func setMaxDecodedStreamBytes(_ maxBytes: Int) {
        precondition(maxBytes >= 0, "maxBytes must be non-negative")
        rupdf_context_set_max_decoded_stream(rawPointer, maxBytes)
    }

    /// Opens a document at a filesystem path using this context's limits.
    public func open(path: String) throws -> RuPDFDocument {
        try RuPDFDocument.open(path: path, context: self)
    }

    /// Opens a document from in-memory bytes using this context's limits.
    public func open(data: Data, hint: String? = nil) throws -> RuPDFDocument {
        try RuPDFDocument.open(data: data, hint: hint, context: self)
    }
}

/// Multi-format document handle supporting PDF, EPUB, XPS, SVG, CBZ, HTML, and Office files.
public final class RuPDFDocument {
    internal let rawPointer: OpaquePointer

    internal init(rawPointer: OpaquePointer) {
        self.rawPointer = rawPointer
    }

    deinit {
        rupdf_document_free(rawPointer)
    }

    /// Opens a document from a filesystem path.
    public static func open(path: String, context: RuPDFContext? = nil) throws -> RuPDFDocument {
        var err: OpaquePointer?
        let handle: OpaquePointer? = path.withCString { cPath in
            rupdf_document_open(context?.rawPointer, cPath, nil, &err)
        }
        guard let handle else {
            throw RuPDFError(taking: err)
        }
        if let err {
            rupdf_error_free(err)
        }
        return RuPDFDocument(rawPointer: handle)
    }

    /// Opens a document from in-memory bytes with an optional filename, extension, or MIME hint.
    public static func open(
        data: Data,
        hint: String? = nil,
        context: RuPDFContext? = nil
    ) throws -> RuPDFDocument {
        var err: OpaquePointer?
        let handle: OpaquePointer? = data.withUnsafeBytes { rawBuffer in
            func callOpen(_ ptr: UnsafePointer<UInt8>, _ count: Int) -> OpaquePointer? {
                if let hint {
                    return hint.withCString { cHint in
                        rupdf_document_open_bytes(
                            context?.rawPointer, ptr, count, cHint, nil, &err
                        )
                    }
                }
                return rupdf_document_open_bytes(
                    context?.rawPointer, ptr, count, nil, nil, &err
                )
            }

            if let base = rawBuffer.baseAddress?.assumingMemoryBound(to: UInt8.self) {
                return callOpen(base, rawBuffer.count)
            }
            var sentinel: UInt8 = 0
            return withUnsafePointer(to: &sentinel) { callOpen($0, 0) }
        }
        guard let handle else {
            throw RuPDFError(taking: err)
        }
        if let err {
            rupdf_error_free(err)
        }
        return RuPDFDocument(rawPointer: handle)
    }

    /// Detected format of the opened document.
    public var format: rupdf_format {
        rupdf_document_format(rawPointer)
    }

    /// Returns `true` when the document is encrypted and requires authentication.
    public var needsPassword: Bool {
        rupdf_document_needs_password(rawPointer)
    }

    /// Authenticates an encrypted PDF with the provided password.
    @discardableResult
    public func authenticate(password: String) throws -> Bool {
        var err: OpaquePointer?
        let unlocked = password.withCString { cPassword in
            rupdf_document_authenticate(rawPointer, cPassword, &err)
        }
        if let err {
            throw RuPDFError(taking: err)
        }
        return unlocked
    }

    /// Number of pages in the document.
    public var pageCount: Int {
        get throws {
            var err: OpaquePointer?
            let count = rupdf_document_page_count(rawPointer, &err)
            if let err {
                throw RuPDFError(taking: err)
            }
            return count
        }
    }

    /// Reads a document metadata field (e.g. `"title"`, `"author"`, `"subject"`, `"creator"`).
    public func metadata(_ key: String) throws -> String? {
        var err: OpaquePointer?
        let rawValue: UnsafeMutablePointer<CChar>? = key.withCString { cKey in
            rupdf_document_metadata(rawPointer, cKey, &err)
        }
        if let err {
            if let rawValue {
                rupdf_string_free(rawValue)
            }
            throw RuPDFError(taking: err)
        }
        guard let rawValue else {
            return nil
        }
        defer {
            rupdf_string_free(rawValue)
        }
        return String(cString: rawValue)
    }

    /// Loads the 0-based page at `index`.
    public func page(at index: Int) throws -> RuPDFPage {
        guard index >= 0 else {
            throw RuPDFError(
                code: RUPDF_ERR_PAGE_OUT_OF_RANGE,
                message: "Page index must be non-negative"
            )
        }
        var err: OpaquePointer?
        guard let ptr = rupdf_document_load_page(rawPointer, index, &err) else {
            throw RuPDFError(taking: err)
        }
        if let err {
            rupdf_error_free(err)
        }
        return RuPDFPage(rawPointer: ptr)
    }
}

/// Single page handle loaded from a `RuPDFDocument`.
public final class RuPDFPage {
    internal let rawPointer: OpaquePointer

    internal init(rawPointer: OpaquePointer) {
        self.rawPointer = rawPointer
    }

    deinit {
        rupdf_page_free(rawPointer)
    }

    /// 0-based page index within the parent document.
    public var index: Int {
        rupdf_page_index(rawPointer)
    }

    /// Page bounding box in points.
    public var bounds: RuPDFRect {
        RuPDFRect(rupdf_page_bounds(rawPointer))
    }

    /// Rasterizes the page at `dpi` dots per inch with an optional alpha channel.
    public func render(dpi: Float = 72.0, alpha: Bool = false) throws -> RuPDFPixmap {
        var config = rupdf_render_config_default()
        config.dpi = dpi
        config.alpha = alpha
        var err: OpaquePointer?
        guard let ptr = rupdf_page_render(rawPointer, &config, &err) else {
            throw RuPDFError(taking: err)
        }
        if let err {
            rupdf_error_free(err)
        }
        return RuPDFPixmap(rawPointer: ptr)
    }

    /// Extracts page text in the requested format (defaults to `"text"`).
    public func extractText(format: String = "text") throws -> String {
        var err: OpaquePointer?
        guard let textPage = rupdf_page_text(rawPointer, nil, &err) else {
            throw RuPDFError(taking: err)
        }
        if let err {
            rupdf_error_free(err)
        }
        defer {
            rupdf_text_page_free(textPage)
        }

        var fmtErr: OpaquePointer?
        let rawText: UnsafeMutablePointer<CChar>? = format.withCString { cFormat in
            rupdf_text_page_to_string(textPage, cFormat, &fmtErr)
        }
        if let fmtErr {
            if let rawText {
                rupdf_string_free(rawText)
            }
            throw RuPDFError(taking: fmtErr)
        }
        guard let rawText else {
            return ""
        }
        defer {
            rupdf_string_free(rawText)
        }
        return String(cString: rawText)
    }
}

/// Rendered pixel buffer returned by `RuPDFPage.render(dpi:alpha:)`.
public final class RuPDFPixmap {
    internal let rawPointer: OpaquePointer

    internal init(rawPointer: OpaquePointer) {
        self.rawPointer = rawPointer
    }

    deinit {
        rupdf_pixmap_free(rawPointer)
    }

    /// Image width in pixels.
    public var width: Int {
        Int(rupdf_pixmap_width(rawPointer))
    }

    /// Image height in pixels.
    public var height: Int {
        Int(rupdf_pixmap_height(rawPointer))
    }

    /// Row stride in bytes.
    public var stride: Int {
        rupdf_pixmap_stride_bytes(rawPointer)
    }

    /// Number of interleaved channels per pixel.
    public var components: Int {
        rupdf_pixmap_channels(rawPointer)
    }

    /// Indicates whether pixels include a premultiplied alpha channel.
    public var hasAlpha: Bool {
        rupdf_pixmap_has_alpha(rawPointer)
    }

    /// Copies the raw interleaved pixel sample bytes into an owned `Data` buffer.
    public func samples() -> Data {
        var length: Int = 0
        guard let ptr = rupdf_pixmap_samples(rawPointer, &length), length > 0 else {
            return Data()
        }
        return Data(bytes: ptr, count: length)
    }

    /// Encodes the pixmap as PNG bytes.
    public func encodePng() throws -> Data {
        var outData: UnsafeMutablePointer<UInt8>?
        var outLen: Int = 0
        var err: OpaquePointer?
        let code = rupdf_pixmap_encode_png(rawPointer, &outData, &outLen, &err)
        if code != RUPDF_ERR_OK || err != nil {
            if let outData {
                rupdf_bytes_free(outData, outLen)
            }
            throw RuPDFError(taking: err, fallbackCode: code)
        }
        guard let outData, outLen > 0 else {
            if let outData {
                rupdf_bytes_free(outData, outLen)
            }
            return Data()
        }
        defer {
            rupdf_bytes_free(outData, outLen)
        }
        return Data(bytes: outData, count: outLen)
    }
}
