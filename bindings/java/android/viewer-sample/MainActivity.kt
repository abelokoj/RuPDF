package org.rupdf.sample

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import android.util.LruCache
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.BottomAppBar
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock
import org.rupdf.Cookie
import org.rupdf.Document
import org.rupdf.Matrix
import org.rupdf.Quad
import org.rupdf.Rect
import org.rupdf.android.AndroidDrawDevice
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Starter Jetpack Compose document viewer demonstrating [Document] and [AndroidDrawDevice]
 * from the `org.rupdf` Android AAR.
 *
 * Capabilities:
 * - System document picker for PDF, EPUB, XPS, CBZ, SVG, HTML, and Office formats
 * - Password unlock prompt for encrypted PDFs
 * - Off-main-thread rendering with [AndroidDrawDevice.drawPage], cooperative [Cookie]
 *   cancellation, and a memory-bounded [LruCache]
 * - Pinch/button zoom, full-document search with quad highlight overlays, text extraction,
 *   and document metadata inspection
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            val colors = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()
            MaterialTheme(colorScheme = colors) {
                RuPDFViewerScreen()
            }
        }
    }
}

private data class DocumentMetadata(
    val fileName: String,
    val format: String,
    val pageCount: Int,
    val title: String?,
    val author: String?,
    val subject: String?,
    val creator: String?,
)

private data class RenderedPage(
    val bitmap: Bitmap,
    val bounds: Rect,
)

private data class PageCacheKey(
    val docToken: Int,
    val pageIndex: Int,
    val widthBucketPx: Int,
)

/**
 * Serializes access to the active native [Document] handle and manages an LRU bitmap cache so
 * rapid scrolling or closing never races with native teardown.
 */
private class RuPdfDocumentController {
    private val lock = ReentrantLock()
    private var document: Document? = null
    private var token: Int = 0

    // Keep up to ~24 MiB of rendered ARGB_8888 page bitmaps in memory.
    private val cache = object : LruCache<PageCacheKey, RenderedPage>(24 * 1024) {
        override fun sizeOf(key: PageCacheKey, value: RenderedPage): Int {
            return max(1, value.bitmap.allocationByteCount / 1024)
        }
    }

    suspend fun openBytes(
        bytes: ByteArray,
        fileName: String,
        password: String? = null,
    ): OpenOutcome = withContext(Dispatchers.IO) {
        lock.withLock {
            val opened = Document.openDocument(bytes, fileName)
            if (opened.needsPassword()) {
                if (password == null) {
                    opened.close()
                    return@withLock OpenOutcome.NeedsPassword
                }
                if (!opened.authenticatePassword(password)) {
                    opened.close()
                    return@withLock OpenOutcome.WrongPassword
                }
            }

            document?.close()
            document = opened
            token += 1
            cache.evictAll()

            val meta = DocumentMetadata(
                fileName = fileName,
                format = opened.getMetaData(Document.META_FORMAT).orEmpty().ifBlank { "Document" },
                pageCount = opened.countPages(),
                title = opened.getMetaData(Document.META_INFO_TITLE)?.takeIf { it.isNotBlank() },
                author = opened.getMetaData(Document.META_INFO_AUTHOR)?.takeIf { it.isNotBlank() },
                subject = opened.getMetaData(Document.META_INFO_SUBJECT)?.takeIf { it.isNotBlank() },
                creator = opened.getMetaData(Document.META_INFO_CREATOR)?.takeIf { it.isNotBlank() },
            )
            OpenOutcome.Opened(meta, token)
        }
    }

    suspend fun renderPage(
        expectedToken: Int,
        pageIndex: Int,
        targetWidthPx: Int,
    ): RenderedPage? = withContext(Dispatchers.IO) {
        val bucketWidth = ((targetWidthPx + 31) / 32) * 32
        val key = PageCacheKey(expectedToken, pageIndex, bucketWidth)
        cache.get(key)?.let { return@withContext it }

        val cookie = Cookie()
        try {
            lock.withLock {
                val doc = document ?: return@withLock null
                if (token != expectedToken || pageIndex !in 0 until doc.countPages()) {
                    return@withLock null
                }
                doc.loadPage(pageIndex).use { page ->
                    val bounds = page.getBounds()
                    val scale = bucketWidth.toFloat() / max(1f, bounds.width())
                    val bitmap = AndroidDrawDevice.drawPage(page, Matrix.Scale(scale), cookie)
                    val rendered = RenderedPage(bitmap = bitmap, bounds = bounds)
                    cache.put(key, rendered)
                    rendered
                }
            }
        } catch (ce: CancellationException) {
            cookie.abort()
            throw ce
        } finally {
            cookie.close()
        }
    }

    suspend fun searchAll(expectedToken: Int, query: String): List<Document.SearchHit> =
        withContext(Dispatchers.IO) {
            lock.withLock {
                val doc = document ?: return@withLock emptyList()
                if (token != expectedToken || query.isBlank()) return@withLock emptyList()
                doc.searchAll(query)
            }
        }

    suspend fun extractPageText(expectedToken: Int, pageIndex: Int): String =
        withContext(Dispatchers.IO) {
            lock.withLock {
                val doc = document ?: return@withLock ""
                if (token != expectedToken || pageIndex !in 0 until doc.countPages()) {
                    return@withLock ""
                }
                doc.loadPage(pageIndex).use { page ->
                    page.toStructuredText().use { st -> st.asText() }
                }
            }
        }

    fun closeSync() {
        lock.withLock {
            cache.evictAll()
            document?.close()
            document = null
        }
    }
}

private sealed interface OpenOutcome {
    data class Opened(val metadata: DocumentMetadata, val token: Int) : OpenOutcome
    data object NeedsPassword : OpenOutcome
    data object WrongPassword : OpenOutcome
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RuPDFViewerScreen() {
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    val scope = rememberCoroutineScope()
    val snackbarHostState = remember { SnackbarHostState() }
    val listState = rememberLazyListState()
    val controller = remember { RuPdfDocumentController() }

    var metadata by remember { mutableStateOf<DocumentMetadata?>(null) }
    var docToken by remember { mutableIntStateOf(0) }
    var zoom by remember { mutableFloatStateOf(1.0f) }

    var pendingBytes by remember { mutableStateOf<ByteArray?>(null) }
    var pendingFileName by remember { mutableStateOf("") }
    var passwordPromptError by remember { mutableStateOf<String?>(null) }
    var showPasswordDialog by remember { mutableStateOf(false) }

    var showSearchBar by remember { mutableStateOf(false) }
    var searchQuery by remember { mutableStateOf("") }
    var searchHits by remember { mutableStateOf<List<Document.SearchHit>>(emptyList()) }
    var activeHitIndex by remember { mutableIntStateOf(-1) }

    var showMetadataDialog by remember { mutableStateOf(false) }
    var extractedTextDialog by remember { mutableStateOf<String?>(null) }

    DisposableEffect(Unit) {
        onDispose { controller.closeSync() }
    }

    fun openDocumentBytes(bytes: ByteArray, fileName: String, password: String? = null) {
        scope.launch {
            try {
                when (val outcome = controller.openBytes(bytes, fileName, password)) {
                    is OpenOutcome.Opened -> {
                        pendingBytes = null
                        showPasswordDialog = false
                        passwordPromptError = null
                        metadata = outcome.metadata
                        docToken = outcome.token
                        zoom = 1.0f
                        searchQuery = ""
                        searchHits = emptyList()
                        activeHitIndex = -1
                        listState.scrollToItem(0)
                    }
                    OpenOutcome.NeedsPassword -> {
                        pendingBytes = bytes
                        pendingFileName = fileName
                        passwordPromptError = null
                        showPasswordDialog = true
                    }
                    OpenOutcome.WrongPassword -> {
                        passwordPromptError = "Incorrect password. Try again."
                        showPasswordDialog = true
                    }
                }
            } catch (e: Exception) {
                snackbarHostState.showSnackbar("Failed to open $fileName: ${e.message}")
            }
        }
    }

    val openPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val loaded = withContext(Dispatchers.IO) { readUriBytes(context, uri) }
            if (loaded == null) {
                snackbarHostState.showSnackbar("Could not read selected file")
            } else {
                openDocumentBytes(loaded.first, loaded.second)
            }
        }
    }

    val currentPageIndex = listState.firstVisibleItemIndex

    Scaffold(
        snackbarHost = { SnackbarHost(snackbarHostState) },
        topBar = {
            Column {
                TopAppBar(
                    title = {
                        Text(
                            text = metadata?.fileName ?: "RuPDF Viewer",
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    },
                    actions = {
                        if (metadata != null) {
                            TextButton(onClick = { showSearchBar = !showSearchBar }) {
                                Text(if (showSearchBar) "Close" else "Search")
                            }
                            TextButton(onClick = { showMetadataDialog = true }) {
                                Text("Info")
                            }
                        }
                        TextButton(onClick = { openPicker.launch(arrayOf("*/*")) }) {
                            Text("Open")
                        }
                    },
                )

                if (showSearchBar && metadata != null) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 12.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedTextField(
                            value = searchQuery,
                            onValueChange = { searchQuery = it },
                            modifier = Modifier.weight(1f),
                            singleLine = true,
                            placeholder = { Text("Find in document") },
                        )
                        FilledTonalButton(
                            onClick = {
                                scope.launch {
                                    val hits = controller.searchAll(docToken, searchQuery)
                                    searchHits = hits
                                    activeHitIndex = if (hits.isNotEmpty()) 0 else -1
                                    if (hits.isNotEmpty()) {
                                        listState.animateScrollToItem(hits[0].page)
                                    } else {
                                        snackbarHostState.showSnackbar("No matches found")
                                    }
                                }
                            },
                        ) {
                            Text("Find")
                        }
                        if (searchHits.isNotEmpty()) {
                            TextButton(
                                onClick = {
                                    activeHitIndex = (activeHitIndex + 1) % searchHits.size
                                    scope.launch {
                                        listState.animateScrollToItem(searchHits[activeHitIndex].page)
                                    }
                                },
                            ) {
                                Text("${activeHitIndex + 1}/${searchHits.size} Next")
                            }
                        }
                    }
                    HorizontalDivider()
                }
            }
        },
        bottomBar = {
            val meta = metadata ?: return@Scaffold
            BottomAppBar {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = "Page ${minOf(currentPageIndex + 1, meta.pageCount)} / ${meta.pageCount}",
                        style = MaterialTheme.typography.labelLarge,
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        OutlinedButton(onClick = { zoom = max(0.75f, zoom - 0.25f) }) {
                            Text("-")
                        }
                        Text("${(zoom * 100).roundToInt()}%")
                        OutlinedButton(onClick = { zoom = minOf(3.0f, zoom + 0.25f) }) {
                            Text("+")
                        }
                        FilledTonalButton(
                            onClick = {
                                scope.launch {
                                    val text = controller.extractPageText(docToken, currentPageIndex)
                                    if (text.isBlank()) {
                                        snackbarHostState.showSnackbar("No selectable text on page ${currentPageIndex + 1}")
                                    } else {
                                        extractedTextDialog = text
                                    }
                                }
                            },
                        ) {
                            Text("Text")
                        }
                    }
                }
            }
        },
    ) { innerPadding ->
        val meta = metadata
        if (meta == null) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(innerPadding)
                    .padding(24.dp),
                contentAlignment = Alignment.Center,
            ) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(
                        text = "Open a document with RuPDF",
                        style = MaterialTheme.typography.headlineSmall,
                    )
                    Spacer(Modifier.height(8.dp))
                    Text(
                        text = "Supports PDF, EPUB, XPS, CBZ, SVG, HTML, DOCX, XLSX, PPTX, and images.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(16.dp))
                    Button(onClick = { openPicker.launch(arrayOf("*/*")) }) {
                        Text("Choose document")
                    }
                }
            }
        } else {
            val hitsByPage = remember(searchHits) {
                searchHits.groupBy { it.page }
            }
            BoxWithConstraints(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(innerPadding)
                    .background(MaterialTheme.colorScheme.surfaceVariant),
            ) {
                val density = LocalDensity.current
                val baseWidthPx = with(density) { (maxWidth - 24.dp).coerceAtLeast(240.dp).roundToPx() }
                val renderWidthPx = (baseWidthPx * zoom).roundToInt().coerceIn(320, 4096)

                LazyColumn(
                    state = listState,
                    modifier = Modifier.fillMaxSize(),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    items(count = meta.pageCount, key = { idx -> "$docToken:$idx" }) { pageIndex ->
                        PageCard(
                            controller = controller,
                            docToken = docToken,
                            pageIndex = pageIndex,
                            renderWidthPx = renderWidthPx,
                            pageHits = hitsByPage[pageIndex].orEmpty(),
                        )
                    }
                }
            }
        }
    }

    if (showPasswordDialog && pendingBytes != null) {
        var passwordInput by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = {
                showPasswordDialog = false
                pendingBytes = null
            },
            title = { Text("Unlock $pendingFileName") },
            text = {
                Column {
                    OutlinedTextField(
                        value = passwordInput,
                        onValueChange = { passwordInput = it },
                        label = { Text("Password") },
                        singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                    )
                    if (passwordPromptError != null) {
                        Spacer(Modifier.height(6.dp))
                        Text(
                            text = passwordPromptError!!,
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
            },
            confirmButton = {
                Button(
                    onClick = {
                        pendingBytes?.let { bytes ->
                            openDocumentBytes(bytes, pendingFileName, passwordInput)
                        }
                    },
                ) {
                    Text("Unlock")
                }
            },
            dismissButton = {
                TextButton(
                    onClick = {
                        showPasswordDialog = false
                        pendingBytes = null
                    },
                ) {
                    Text("Cancel")
                }
            },
        )
    }

    if (showMetadataDialog && metadata != null) {
        val m = metadata!!
        AlertDialog(
            onDismissRequest = { showMetadataDialog = false },
            title = { Text("Document metadata") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("File: ${m.fileName}")
                    Text("Format: ${m.format}")
                    Text("Pages: ${m.pageCount}")
                    m.title?.let { Text("Title: $it") }
                    m.author?.let { Text("Author: $it") }
                    m.subject?.let { Text("Subject: $it") }
                    m.creator?.let { Text("Creator: $it") }
                }
            },
            confirmButton = {
                TextButton(onClick = { showMetadataDialog = false }) {
                    Text("Close")
                }
            },
        )
    }

    extractedTextDialog?.let { pageText ->
        AlertDialog(
            onDismissRequest = { extractedTextDialog = null },
            title = { Text("Page ${currentPageIndex + 1} text") },
            text = {
                Text(
                    text = pageText,
                    modifier = Modifier
                        .height(320.dp)
                        .verticalScroll(rememberScrollState()),
                    style = MaterialTheme.typography.bodySmall,
                )
            },
            confirmButton = {
                Button(
                    onClick = {
                        clipboard.setText(AnnotatedString(pageText))
                        extractedTextDialog = null
                        scope.launch {
                            snackbarHostState.showSnackbar("Copied page text to clipboard")
                        }
                    },
                ) {
                    Text("Copy")
                }
            },
            dismissButton = {
                TextButton(onClick = { extractedTextDialog = null }) {
                    Text("Close")
                }
            },
        )
    }
}

@Composable
private fun PageCard(
    controller: RuPdfDocumentController,
    docToken: Int,
    pageIndex: Int,
    renderWidthPx: Int,
    pageHits: List<Document.SearchHit>,
) {
    var rendered by remember(docToken, pageIndex) { mutableStateOf<RenderedPage?>(null) }

    LaunchedEffect(docToken, pageIndex, renderWidthPx) {
        rendered = controller.renderPage(docToken, pageIndex, renderWidthPx)
    }

    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp),
        shadowElevation = 2.dp,
        color = Color.White,
    ) {
        val current = rendered
        if (current == null) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(612f / 792f),
                contentAlignment = Alignment.Center,
            ) {
                CircularProgressIndicator()
            }
        } else {
            val aspect = max(0.1f, current.bounds.width() / max(1f, current.bounds.height()))
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(aspect),
            ) {
                Image(
                    bitmap = current.bitmap.asImageBitmap(),
                    contentDescription = "Page ${pageIndex + 1}",
                    contentScale = ContentScale.FillBounds,
                    modifier = Modifier.fillMaxSize(),
                )
                if (pageHits.isNotEmpty()) {
                    SearchHighlightOverlay(
                        pageBounds = current.bounds,
                        hits = pageHits,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
        }
    }
}

@Composable
private fun SearchHighlightOverlay(
    pageBounds: Rect,
    hits: List<Document.SearchHit>,
    modifier: Modifier = Modifier,
) {
    val highlightColor = Color(0x66F5B92D)
    Canvas(modifier = modifier) {
        val scaleX = size.width / max(1f, pageBounds.width())
        val scaleY = size.height / max(1f, pageBounds.height())
        for (hit in hits) {
            for (quad: Quad in hit.quads) {
                val rect = quad.toRect()
                drawRect(
                    color = highlightColor,
                    topLeft = Offset(
                        x = (rect.x0 - pageBounds.x0) * scaleX,
                        y = (rect.y0 - pageBounds.y0) * scaleY,
                    ),
                    size = Size(
                        width = max(2f, rect.width() * scaleX),
                        height = max(2f, rect.height() * scaleY),
                    ),
                )
            }
        }
    }
}

private fun readUriBytes(context: Context, uri: Uri): Pair<ByteArray, String>? {
    var displayName = uri.lastPathSegment?.substringAfterLast('/') ?: "document.pdf"
    context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
        val nameCol = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
        if (nameCol >= 0 && cursor.moveToFirst()) {
            cursor.getString(nameCol)?.takeIf { it.isNotBlank() }?.let { displayName = it }
        }
    }
    val bytes = context.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: return null
    return bytes to displayName
}
