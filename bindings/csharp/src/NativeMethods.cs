using System.Runtime.InteropServices;

namespace RuPDF.Native;

[StructLayout(LayoutKind.Sequential)]
internal struct NativePoint
{
    public float X;
    public float Y;
}

[StructLayout(LayoutKind.Sequential)]
internal struct NativeRect
{
    public float X0;
    public float Y0;
    public float X1;
    public float Y1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct NativeIRect
{
    public int X0;
    public int Y0;
    public int X1;
    public int Y1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct NativeQuad
{
    public NativePoint Ul;
    public NativePoint Ur;
    public NativePoint Ll;
    public NativePoint Lr;
}

[StructLayout(LayoutKind.Sequential)]
internal struct NativeMatrix
{
    public float A;
    public float B;
    public float C;
    public float D;
    public float E;
    public float F;
}

[StructLayout(LayoutKind.Sequential)]
internal struct NativeLayout
{
    public float Width;
    public float Height;
    public float FontSize;
    public nint UserCss;
    public byte DocumentCss;
}

[StructLayout(LayoutKind.Sequential)]
internal struct NativeOpenOptions
{
    public nint Password;
    public NativeLayout Layout;
    public nuint MaxBitmapBytes;
    public nuint MaxDecodedStreamBytes;
    public nint Cancel;
    public nint Resources;
}

[StructLayout(LayoutKind.Sequential)]
internal struct NativeRenderConfig
{
    public float Dpi;
    public float Rotation;
    public byte HasTransform;
    public NativeMatrix Transform;
    public byte HasArea;
    public NativeIRect Area;
    public nint ColorSpace;
    public byte Alpha;
    public byte TransparentBackground;
    public byte Depth16;
    public int AntiAliasing;
    public int Parts;
    public int Usage;
    public nint Cancel;
}

[StructLayout(LayoutKind.Sequential)]
internal struct NativePlacement
{
    public NativeRect Area;
    public NativeRect Filled;
    public float Scale;
    public byte More;
}

internal static partial class NativeMethods
{
    private const string LibName = "rupdf_c";

    // =========================================================================
    // Version, Geometry, Memory, Errors
    // =========================================================================

    [LibraryImport(LibName)]
    internal static partial nint rupdf_version();

    [LibraryImport(LibName)]
    internal static partial uint rupdf_abi_version();

    [LibraryImport(LibName)]
    internal static partial NativeLayout rupdf_layout_default();

    [LibraryImport(LibName)]
    internal static partial NativeOpenOptions rupdf_open_options_default();

    [LibraryImport(LibName)]
    internal static partial NativeRenderConfig rupdf_render_config_default();

    [LibraryImport(LibName)]
    internal static partial NativeMatrix rupdf_matrix_identity();

    [LibraryImport(LibName)]
    internal static partial NativeMatrix rupdf_matrix_concat(NativeMatrix a, NativeMatrix b);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_matrix_invert(NativeMatrix m, out NativeMatrix inverted);

    [LibraryImport(LibName)]
    internal static partial NativePoint rupdf_matrix_transform_point(NativeMatrix m, NativePoint p);

    [LibraryImport(LibName)]
    internal static partial NativeRect rupdf_matrix_transform_rect(NativeMatrix m, NativeRect r);

    [LibraryImport(LibName)]
    internal static partial void rupdf_string_free(nint ptr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_bytes_free(nint ptr, nuint len);

    [LibraryImport(LibName)]
    internal static partial int rupdf_error_get_code(nint err);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_error_message(nint err);

    [LibraryImport(LibName)]
    internal static partial void rupdf_error_free(nint err);

    [LibraryImport(LibName)]
    internal static partial int rupdf_last_error_code();

    [LibraryImport(LibName)]
    internal static partial nint rupdf_last_error_message();

    [LibraryImport(LibName)]
    internal static partial void rupdf_clear_error();

    // =========================================================================
    // Context, CancelToken, ColorSpace, Archive
    // =========================================================================

    [LibraryImport(LibName)]
    internal static partial nint rupdf_context_new();

    [LibraryImport(LibName)]
    internal static partial void rupdf_context_set_max_bitmap(SafeContextHandle ctx, nuint maxBytes);

    [LibraryImport(LibName)]
    internal static partial void rupdf_context_set_max_decoded_stream(SafeContextHandle ctx, nuint maxBytes);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_context_max_bitmap(SafeContextHandle ctx);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_context_take_warnings(SafeContextHandle ctx, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_context_free(nint ctx);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_cancel_token_new();

    [LibraryImport(LibName)]
    internal static partial nint rupdf_cancel_token_clone(SafeCancelTokenHandle token);

    [LibraryImport(LibName)]
    internal static partial void rupdf_cancel_token_cancel(SafeCancelTokenHandle token);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_cancel_token_is_cancelled(SafeCancelTokenHandle token);

    [LibraryImport(LibName)]
    internal static partial void rupdf_cancel_token_free(nint token);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_color_space_device_gray();

    [LibraryImport(LibName)]
    internal static partial nint rupdf_color_space_device_rgb();

    [LibraryImport(LibName)]
    internal static partial nint rupdf_color_space_device_bgr();

    [LibraryImport(LibName)]
    internal static partial nint rupdf_color_space_device_cmyk();

    [LibraryImport(LibName)]
    internal static unsafe partial nint rupdf_color_space_from_icc(
        byte* data, nuint len, nuint components, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_color_space_components(SafeColorSpaceHandle cs);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_color_space_name(SafeColorSpaceHandle cs, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_color_space_free(nint cs);

    [LibraryImport(LibName)]
    internal static unsafe partial nint rupdf_archive_open_bytes(byte* data, nuint len, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_archive_open_folder(string path, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_archive_entry_count(SafeArchiveHandle archive);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_archive_entry_name(SafeArchiveHandle archive, nuint index, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_archive_contains(SafeArchiveHandle archive, string name);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_archive_read_entry(
        SafeArchiveHandle archive, string name, nuint maxBytes, out nint outData, out nuint outLen, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_archive_free(nint archive);

    // =========================================================================
    // Document, Page, DisplayList, Outline, Link, OfficeDocument
    // =========================================================================

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static unsafe partial nint rupdf_document_open(
        nint ctx, string path, NativeOpenOptions* opts, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static unsafe partial nint rupdf_document_open_bytes(
        nint ctx, byte* data, nuint len, string? hint, NativeOpenOptions* opts, out nint outErr);

    [LibraryImport(LibName)]
    internal static unsafe partial nint rupdf_document_open_bytes_as(
        nint ctx, byte* data, nuint len, int format, NativeOpenOptions* opts, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_document_clone(SafeDocumentHandle doc);

    [LibraryImport(LibName)]
    internal static partial int rupdf_document_format(SafeDocumentHandle doc);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_document_page_count(SafeDocumentHandle doc, out nint outErr);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_document_needs_password(SafeDocumentHandle doc);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_document_authenticate(SafeDocumentHandle doc, string password, out nint outErr);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_document_is_reflowable(SafeDocumentHandle doc);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static unsafe partial bool rupdf_document_layout(SafeDocumentHandle doc, NativeLayout* layout, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_document_metadata(SafeDocumentHandle doc, string key, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_document_page_label(SafeDocumentHandle doc, nuint pageIndex, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_document_outline(SafeDocumentHandle doc, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_document_load_page(SafeDocumentHandle doc, nuint index, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_document_search(SafeDocumentHandle doc, string needle, string? options, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_document_take_warnings(SafeDocumentHandle doc, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_document_free(nint doc);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_page_index(SafePageHandle page);

    [LibraryImport(LibName)]
    internal static partial NativeRect rupdf_page_bounds(SafePageHandle page);

    [LibraryImport(LibName)]
    internal static unsafe partial nint rupdf_page_render(SafePageHandle page, NativeRenderConfig* config, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_page_display_list(SafePageHandle page, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_page_text(SafePageHandle page, string? options, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_page_search(SafePageHandle page, string needle, string? options, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_page_links(SafePageHandle page, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_page_free(nint page);

    [LibraryImport(LibName)]
    internal static partial NativeRect rupdf_display_list_bounds(SafeDisplayListHandle list);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_display_list_len(SafeDisplayListHandle list);

    [LibraryImport(LibName)]
    internal static unsafe partial nint rupdf_display_list_render(SafeDisplayListHandle list, NativeRenderConfig* config, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_display_list_text(SafeDisplayListHandle list, string? options, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_display_list_free(nint list);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_outline_count(SafeOutlineHandle outline);

    [LibraryImport(LibName)]
    internal static partial uint rupdf_outline_level(SafeOutlineHandle outline, nuint index);

    [LibraryImport(LibName)]
    internal static partial int rupdf_outline_page(SafeOutlineHandle outline, nuint index);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_outline_is_open(SafeOutlineHandle outline, nuint index);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_outline_title(SafeOutlineHandle outline, nuint index, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_outline_uri(SafeOutlineHandle outline, nuint index, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_outline_free(nint outline);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_link_count(SafeLinkHandle links);

    [LibraryImport(LibName)]
    internal static partial NativeRect rupdf_link_rect(SafeLinkHandle links, nuint index);

    [LibraryImport(LibName)]
    internal static partial int rupdf_link_dest_page(SafeLinkHandle links, nuint index);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_link_uri(SafeLinkHandle links, nuint index, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial NativeQuad rupdf_link_quad(SafeLinkHandle links, nuint index);

    [LibraryImport(LibName)]
    internal static partial void rupdf_link_free(nint links);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static unsafe partial nint rupdf_office_document_open(
        nint ctx, string path, NativeLayout* layout, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static unsafe partial nint rupdf_office_document_open_bytes(
        nint ctx, byte* data, nuint len, string? hint, NativeLayout* layout, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_office_document_format(SafeOfficeDocumentHandle office);

    [LibraryImport(LibName)]
    internal static partial int rupdf_office_document_layout(
        SafeOfficeDocumentHandle office, float width, float height, float fontSize, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_office_document_page_count(SafeOfficeDocumentHandle office, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial NativeRect rupdf_office_document_page_bounds(
        SafeOfficeDocumentHandle office, nuint pageIndex, out nint outErr);

    [LibraryImport(LibName)]
    internal static unsafe partial nint rupdf_office_document_render_page(
        SafeOfficeDocumentHandle office, nuint pageIndex, NativeRenderConfig* config, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_office_document_to_pdf_bytes(
        SafeOfficeDocumentHandle office, out nint outData, out nuint outLen, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_office_document_convert(
        SafeOfficeDocumentHandle office, string outPath, string? formatName, string? options, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_office_document_as_document(SafeOfficeDocumentHandle office, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_office_document_free(nint office);

    // =========================================================================
    // Pixmap
    // =========================================================================

    [LibraryImport(LibName)]
    internal static partial uint rupdf_pixmap_width(SafePixmapHandle pixmap);

    [LibraryImport(LibName)]
    internal static partial uint rupdf_pixmap_height(SafePixmapHandle pixmap);

    [LibraryImport(LibName)]
    internal static partial NativeIRect rupdf_pixmap_area(SafePixmapHandle pixmap);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_pixmap_channels(SafePixmapHandle pixmap);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_pixmap_stride_bytes(SafePixmapHandle pixmap);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_pixmap_has_alpha(SafePixmapHandle pixmap);

    [LibraryImport(LibName)]
    internal static partial byte rupdf_pixmap_bits_per_sample(SafePixmapHandle pixmap);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pixmap_samples(SafePixmapHandle pixmap, out nuint outLen);

    [LibraryImport(LibName)]
    internal static partial void rupdf_pixmap_resolution(
        SafePixmapHandle pixmap, out float outXDpi, out float outYDpi);

    [LibraryImport(LibName)]
    internal static partial void rupdf_pixmap_clear(SafePixmapHandle pixmap, [MarshalAs(UnmanagedType.U1)] bool transparent);

    [LibraryImport(LibName)]
    internal static partial void rupdf_pixmap_invert(SafePixmapHandle pixmap);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pixmap_invert_luminance(SafePixmapHandle pixmap, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_pixmap_gamma(SafePixmapHandle pixmap, float power);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pixmap_tint(
        SafePixmapHandle pixmap, byte br, byte bg, byte bb, byte wr, byte wg, byte wb, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pixmap_convert(SafePixmapHandle pixmap, SafeColorSpaceHandle cs, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pixmap_to_opaque(SafePixmapHandle pixmap, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pixmap_crop(SafePixmapHandle pixmap, NativeIRect area, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pixmap_subsample(SafePixmapHandle pixmap, byte shift, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pixmap_deskew(SafePixmapHandle pixmap, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pixmap_autowarp(SafePixmapHandle pixmap, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pixmap_encode_png(
        SafePixmapHandle pixmap, out nint outData, out nuint outLen, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pixmap_encode_jpeg(
        SafePixmapHandle pixmap, byte quality, out nint outData, out nuint outLen, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pixmap_save_png(SafePixmapHandle pixmap, string path, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pixmap_save_jpeg(SafePixmapHandle pixmap, string path, byte quality, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_pixmap_free(nint pixmap);

    // =========================================================================
    // Structured Text & Search
    // =========================================================================

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_text_page_to_string(SafeTextPageHandle textPage, string? formatName, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial NativeRect rupdf_text_page_bounds(SafeTextPageHandle textPage);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_text_page_block_count(SafeTextPageHandle textPage);

    [LibraryImport(LibName)]
    internal static partial NativeRect rupdf_text_page_block_bounds(SafeTextPageHandle textPage, nuint index);

    [LibraryImport(LibName)]
    internal static partial int rupdf_text_page_block_kind(SafeTextPageHandle textPage, nuint index);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_text_page_line_count(SafeTextPageHandle textPage);

    [LibraryImport(LibName)]
    internal static partial NativeRect rupdf_text_page_line_bounds(SafeTextPageHandle textPage, nuint index);

    [LibraryImport(LibName)]
    internal static partial float rupdf_text_page_line_font_size(SafeTextPageHandle textPage, nuint index);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_text_page_line_text(SafeTextPageHandle textPage, nuint index, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_text_page_table_count(SafeTextPageHandle textPage);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_text_page_table_csv(SafeTextPageHandle textPage, nuint index, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_text_page_copy_selection(
        SafeTextPageHandle textPage, NativePoint a, NativePoint b, int mode, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_text_page_search(
        SafeTextPageHandle textPage, string needle, string? options, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_text_page_free(nint textPage);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_search_hit_count(SafeSearchHitHandle hits);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_search_hit_page(SafeSearchHitHandle hits, nuint index);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_search_hit_quad_count(SafeSearchHitHandle hits, nuint index);

    [LibraryImport(LibName)]
    internal static partial NativeQuad rupdf_search_hit_quad(SafeSearchHitHandle hits, nuint index, nuint quadIndex);

    [LibraryImport(LibName)]
    internal static partial NativeRect rupdf_search_hit_rect(SafeSearchHitHandle hits, nuint index);

    [LibraryImport(LibName)]
    internal static partial void rupdf_search_hit_free(nint hits);

    // =========================================================================
    // Story, DocumentWriter, Conversion, Comparison, Validation
    // =========================================================================

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_story_new(
        string html, string? userCss, float fontSize, nint archive, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_story_append_element(
        SafeStoryHandle story, string tag, string? text, string? styleProp, string? styleVal, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_story_place(
        SafeStoryHandle story, NativeRect area, out NativePlacement outPlacement, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_story_place_fitted(
        SafeStoryHandle story, NativeRect area, int fitMode, float minVal, float maxVal,
        out NativePlacement outPlacement, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_story_draw_to_display_list(
        SafeStoryHandle story, NativeRect bounds, NativeMatrix transform, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_story_draw_to_writer(
        SafeStoryHandle story, SafeWriterHandle writer, NativeRect pageBounds, NativeMatrix transform, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_story_advance(SafeStoryHandle story);

    [LibraryImport(LibName)]
    internal static partial void rupdf_story_restart(SafeStoryHandle story);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_story_is_finished(SafeStoryHandle story);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_story_cancel_token(SafeStoryHandle story, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_story_write_pdf_bytes(
        SafeStoryHandle story, NativeRect pageBounds, NativeRect contentRect,
        out nint outData, out nuint outLen, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_story_free(nint story);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_writer_new_path(
        string outPath, string? formatName, string? options, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_writer_new_memory(
        string formatName, string? options, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_writer_set_info(
        SafeWriterHandle writer, string? title, string? author, string? subject, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_writer_add_page(SafeWriterHandle writer, SafeDisplayListHandle displayList, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_writer_finish(SafeWriterHandle writer, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_writer_finish_bytes(
        SafeWriterHandle writer, out nint outData, out nuint outLen, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_writer_free(nint writer);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static unsafe partial int rupdf_document_convert_to_path(
        SafeDocumentHandle doc, string outPath, string? formatName, string? options,
        nuint* pages, nuint pageCount, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static unsafe partial int rupdf_document_convert_to_bytes(
        SafeDocumentHandle doc, string formatName, string? options,
        nuint* pages, nuint pageCount, out nint outData, out nuint outLen, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_document_compare(
        SafeDocumentHandle left, SafeDocumentHandle right, int mode, float dpi, out nint outErr);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_comparison_report_is_equal(SafeComparisonReportHandle report);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_comparison_report_differing_page_count(SafeComparisonReportHandle report);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_comparison_report_summary(SafeComparisonReportHandle report, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_comparison_report_free(nint report);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_document_validate_pdf(
        SafeDocumentHandle doc, string? pdfaLevel, string? pdfuaLevel, out nint outErr);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_validation_report_is_valid(SafeValidationReportHandle report);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_validation_report_violation_count(SafeValidationReportHandle report);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_validation_report_violation(
        SafeValidationReportHandle report, nuint index, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_validation_report_free(nint report);

    // =========================================================================
    // PDF, Annotations, Widgets, Signatures, Barcodes, OCR
    // =========================================================================

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_new();

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_from_document(SafeDocumentHandle doc, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_to_document(SafePdfHandle pdf, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial uint rupdf_pdf_version(SafePdfHandle pdf);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_pdf_page_count(SafePdfHandle pdf);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_permissions(SafePdfHandle pdf);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_insert_blank_page(
        SafePdfHandle pdf, nuint at, float width, float height, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_delete_page(SafePdfHandle pdf, nuint at, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_move_page(
        SafePdfHandle pdf, nuint fromIndex, nuint toIndex, out nint outErr);

    [LibraryImport(LibName)]
    internal static unsafe partial int rupdf_pdf_rearrange_pages(
        SafePdfHandle pdf, nuint* order, nuint orderLen, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_merge_from(SafePdfHandle dst, SafePdfHandle src, out nint outErr);

    [LibraryImport(LibName)]
    internal static unsafe partial int rupdf_pdf_graft_pages(
        SafePdfHandle dst, SafePdfHandle src, nuint* srcPages, nuint srcCount, nuint at, out nint outErr);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_pdf_undo(SafePdfHandle pdf);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_pdf_redo(SafePdfHandle pdf);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_pdf_can_undo(SafePdfHandle pdf);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_pdf_can_redo(SafePdfHandle pdf);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_save_to_bytes(
        SafePdfHandle pdf, [MarshalAs(UnmanagedType.U1)] bool incremental, byte garbage,
        [MarshalAs(UnmanagedType.U1)] bool compress, out nint outData, out nuint outLen, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_save_to_path(
        SafePdfHandle pdf, string path, [MarshalAs(UnmanagedType.U1)] bool incremental, byte garbage,
        [MarshalAs(UnmanagedType.U1)] bool compress, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_save_to_bytes_with_options(
        SafePdfHandle pdf, string? options, out nint outData, out nuint outLen, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_save_with_options(
        SafePdfHandle pdf, string path, string? options, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_export_xfdf(SafePdfHandle pdf, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_import_xfdf(SafePdfHandle pdf, string xfdfXml, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_export_fdf(
        SafePdfHandle pdf, out nint outData, out nuint outLen, out nint outErr);

    [LibraryImport(LibName)]
    internal static unsafe partial int rupdf_pdf_import_fdf(
        SafePdfHandle pdf, byte* data, nuint len, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_pdf_free(nint pdf);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_pdf_annot_count(SafePdfHandle pdf, nuint pageIndex, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_annot_get(
        SafePdfHandle pdf, nuint pageIndex, nuint annotIndex, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_pdf_annot_create(
        SafePdfHandle pdf, nuint pageIndex, string kindName, NativeRect rect,
        string? contents, string? author, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_annot_set_contents(
        SafePdfHandle pdf, SafeAnnotHandle annot, string contents, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_annot_set_author(
        SafePdfHandle pdf, SafeAnnotHandle annot, string author, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_annot_set_rect(
        SafePdfHandle pdf, SafeAnnotHandle annot, NativeRect rect, out nint outErr);

    [LibraryImport(LibName)]
    internal static unsafe partial int rupdf_pdf_annot_set_color(
        SafePdfHandle pdf, SafeAnnotHandle annot, float* components, nuint count, out nint outErr);

    [LibraryImport(LibName)]
    internal static unsafe partial int rupdf_pdf_annot_set_interior_color(
        SafePdfHandle pdf, SafeAnnotHandle annot, float* components, nuint count, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_annot_set_opacity(
        SafePdfHandle pdf, SafeAnnotHandle annot, float opacity, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_annot_set_flags(
        SafePdfHandle pdf, SafeAnnotHandle annot, uint flags, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_annot_set_border_width(
        SafePdfHandle pdf, SafeAnnotHandle annot, float width, out nint outErr);

    [LibraryImport(LibName)]
    internal static unsafe partial int rupdf_pdf_annot_set_quad_points(
        SafePdfHandle pdf, SafeAnnotHandle annot, NativeQuad* quads, nuint count, out nint outErr);

    [LibraryImport(LibName)]
    internal static unsafe partial int rupdf_pdf_annot_set_vertices(
        SafePdfHandle pdf, SafeAnnotHandle annot, NativePoint* points, nuint count, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_annot_update(SafePdfHandle pdf, SafeAnnotHandle annot, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_annot_delete(SafePdfHandle pdf, SafeAnnotHandle annot, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_annot_subtype(SafeAnnotHandle annot, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial NativeRect rupdf_annot_rect(SafeAnnotHandle annot);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_annot_contents(SafeAnnotHandle annot, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_annot_author(SafeAnnotHandle annot, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial float rupdf_annot_opacity(SafeAnnotHandle annot);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_annot_page(SafeAnnotHandle annot);

    [LibraryImport(LibName)]
    internal static partial uint rupdf_annot_flags(SafeAnnotHandle annot);

    [LibraryImport(LibName)]
    internal static partial float rupdf_annot_border_width(SafeAnnotHandle annot);

    [LibraryImport(LibName)]
    internal static unsafe partial nuint rupdf_annot_color(SafeAnnotHandle annot, float* outComponents);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_annot_quad_count(SafeAnnotHandle annot);

    [LibraryImport(LibName)]
    internal static partial NativeQuad rupdf_annot_quad(SafeAnnotHandle annot, nuint index);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_annot_vertex_count(SafeAnnotHandle annot);

    [LibraryImport(LibName)]
    internal static partial NativePoint rupdf_annot_vertex(SafeAnnotHandle annot, nuint index);

    [LibraryImport(LibName)]
    internal static partial void rupdf_annot_free(nint annot);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_pdf_widget_count(SafePdfHandle pdf);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_widget_get(SafePdfHandle pdf, nuint index, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_pdf_widget_find(SafePdfHandle pdf, string name, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_pdf_widget_create(
        SafePdfHandle pdf, nuint pageIndex, string name, string kindName, NativeRect rect, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_widget_set_value(
        SafePdfHandle pdf, SafeWidgetHandle widget, string value, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_widget_name(SafeWidgetHandle widget, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_widget_kind(SafeWidgetHandle widget, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_widget_value(SafeWidgetHandle widget, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial NativeRect rupdf_widget_rect(SafeWidgetHandle widget);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_widget_is_read_only(SafeWidgetHandle widget);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_widget_is_checked(SafeWidgetHandle widget);

    [LibraryImport(LibName)]
    internal static partial uint rupdf_widget_object_number(SafeWidgetHandle widget);

    [LibraryImport(LibName)]
    internal static partial void rupdf_widget_free(nint widget);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_verify_signatures(SafePdfHandle pdf, out nint outErr);

    [LibraryImport(LibName)]
    internal static unsafe partial nint rupdf_pdf_verify_signatures_with_roots(
        SafePdfHandle pdf, nint* rootCerts, nuint* rootLens, nuint rootCount, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_signature_report_count(SafeSignatureReportHandle report);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_signature_report_is_valid(SafeSignatureReportHandle report, nuint index);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_signature_report_crypto_valid(SafeSignatureReportHandle report, nuint index);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_signature_report_chain_trusted(SafeSignatureReportHandle report, nuint index);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_signature_report_intact(SafeSignatureReportHandle report, nuint index);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_signature_report_field_name(SafeSignatureReportHandle report, nuint index, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_signature_report_signer_name(SafeSignatureReportHandle report, nuint index, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial void rupdf_signature_report_free(nint report);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static unsafe partial int rupdf_pdf_sign_pkcs12(
        SafePdfHandle pdf, byte* pkcs12Data, nuint pkcs12Len, string password,
        string? fieldName, string? reason, string? location, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_verify_signatures_json(SafePdfHandle pdf, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_clear_signatures(
        SafePdfHandle pdf, string? fieldName, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_bake(
        SafePdfHandle pdf, [MarshalAs(UnmanagedType.U1)] bool annotations,
        [MarshalAs(UnmanagedType.U1)] bool forms, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static unsafe partial int rupdf_pdf_redact_rects(
        SafePdfHandle pdf, nuint pageIndex, NativeRect* rects, nuint rectCount,
        string? overlayText, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_rewrite_images(
        SafePdfHandle pdf, float targetDpi, byte jpegQuality, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_subset_fonts(SafePdfHandle pdf, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_deduplicate(SafePdfHandle pdf, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_recolor(SafePdfHandle pdf, string targetColors, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_trim(SafePdfHandle pdf, string? boxName, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_poster(SafePdfHandle pdf, uint cols, uint rows, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_audit_json(SafePdfHandle pdf, nuint topN, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_pdf_layer_count(SafePdfHandle pdf);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_layer_name(SafePdfHandle pdf, nuint index, out nint outErr);

    [LibraryImport(LibName)]
    [return: MarshalAs(UnmanagedType.U1)]
    internal static partial bool rupdf_pdf_layer_is_visible(SafePdfHandle pdf, nuint index);

    [LibraryImport(LibName)]
    internal static partial int rupdf_pdf_layer_set_visible(
        SafePdfHandle pdf, nuint index, [MarshalAs(UnmanagedType.U1)] bool visible, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_pdf_embedded_file_count(SafePdfHandle pdf);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_embedded_file_name(SafePdfHandle pdf, nuint index, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_embedded_file_extract(
        SafePdfHandle pdf, string name, out nint outData, out nuint outLen, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static unsafe partial int rupdf_pdf_embedded_file_add(
        SafePdfHandle pdf, string name, byte* data, nuint len,
        string? mimeType, string? description, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_embedded_file_delete(
        SafePdfHandle pdf, string name, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_set_collection(
        SafePdfHandle pdf, string? viewMode, string? initialDoc, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_pdf_extract_invoice(SafePdfHandle pdf, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static unsafe partial int rupdf_pdf_embed_invoice(
        SafePdfHandle pdf, byte* xmlData, nuint xmlLen, string? standard, string? profile, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_set_outline_json(
        SafePdfHandle pdf, string outlineJson, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int rupdf_pdf_add_ocr_layer_json(
        SafePdfHandle pdf, nuint pageIndex, string wordsJson, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_barcode_encode(string formatName, string payload, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial uint rupdf_barcode_width(SafeBarcodeHandle barcode);

    [LibraryImport(LibName)]
    internal static partial uint rupdf_barcode_height(SafeBarcodeHandle barcode);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_barcode_to_pixmap(SafeBarcodeHandle barcode, uint scale, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_barcode_to_svg(SafeBarcodeHandle barcode, float modulePx, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_barcode_to_display_list(SafeBarcodeHandle barcode, NativeRect rect, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_barcode_decode_pixmap(SafePixmapHandle pixmap, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_barcode_decode_page(SafePageHandle page, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_barcode_result_count(SafeBarcodeResultHandle result);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_barcode_result_format(SafeBarcodeResultHandle result, nuint index, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_barcode_result_text(SafeBarcodeResultHandle result, nuint index, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial NativeQuad rupdf_barcode_result_quad(SafeBarcodeResultHandle result, nuint index);

    [LibraryImport(LibName)]
    internal static partial void rupdf_barcode_free(nint barcode);

    [LibraryImport(LibName)]
    internal static partial void rupdf_barcode_result_free(nint result);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_ocr_engine_new_ocrs(
        string? modelDir, string? language, out nint outErr);

    [LibraryImport(LibName)]
    internal static unsafe partial nint rupdf_ocr_engine_new_ocrs_from_bytes(
        byte* detectionData, nuint detectionLen, byte* recognitionData, nuint recognitionLen,
        out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_ocr_engine_new_template();

    [LibraryImport(LibName)]
    internal static partial nint rupdf_ocr_engine_new_builtin();

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_ocr_engine_new_neural(string? modelDir, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_ocr_engine_name(SafeOcrEngineHandle engine, out nint outErr);

    [LibraryImport(LibName, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nint rupdf_ocr_recognize_pixmap(
        SafeOcrEngineHandle engine, SafePixmapHandle pixmap, string? language, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial nint rupdf_ocr_result_text(SafeOcrResultHandle result, out nint outErr);

    [LibraryImport(LibName)]
    internal static partial float rupdf_ocr_result_confidence(SafeOcrResultHandle result);

    [LibraryImport(LibName)]
    internal static partial nuint rupdf_ocr_result_block_count(SafeOcrResultHandle result);

    [LibraryImport(LibName)]
    internal static partial void rupdf_ocr_engine_free(nint engine);

    [LibraryImport(LibName)]
    internal static partial void rupdf_ocr_result_free(nint result);
}
