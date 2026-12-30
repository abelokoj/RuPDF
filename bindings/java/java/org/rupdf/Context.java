package org.rupdf;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.AccessDeniedException;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.FileAlreadyExistsException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Locale;

/**
 * Native library initialization and global RuPDF runtime configuration.
 *
 * <p>RuPDF's Rust core is completely thread-safe and requires no thread-local context pinning.
 * {@code Context} handles native library loading (including deterministic version- and
 * SHA-256-cached extraction of the platform-matching native binary bundled under
 * {@code META-INF/native/} inside the JAR), version inspection, anti-aliasing defaults, ICC
 * color-management configuration, and handle-leak diagnostics.
 */
public final class Context {
    private static final Object INIT_LOCK = new Object();
    private static final int STREAM_BUFFER_SIZE = 8192;
    private static volatile boolean initialized = false;
    private static boolean nativeLoaded = false;
    private static volatile int aaLevel = 8;
    private static volatile boolean iccEnabled = true;

    private Context() {}

    /**
     * Loads the native {@code rupdf_java} shared library if it has not already been loaded.
     *
     * <p>Lookup order:
     * <ol>
     *   <li>Explicit path set via system property {@code rupdf.library.path}.</li>
     *   <li>Bundled platform library under {@code /META-INF/native/<os>-<arch>/} extracted once
     *       into a deterministic cache directory under {@code java.io.tmpdir/rupdf-native/}
     *       keyed by version and SHA-256 digest (skipped on Android, which loads JNI libraries
     *       from the APK).</li>
     *   <li>Standard JVM lookup via {@link System#loadLibrary(String)} ({@code rupdf_java}).</li>
     * </ol>
     */
    public static void init() {
        if (initialized) {
            return;
        }
        synchronized (INIT_LOCK) {
            if (initialized || nativeLoaded) {
                return;
            }
            String explicitPath = System.getProperty("rupdf.library.path");
            if (explicitPath != null && !explicitPath.isBlank()) {
                System.load(explicitPath);
            } else {
                Throwable bundledError = null;
                boolean loadedFromJar = false;
                if (!isAndroidRuntime()) {
                    try {
                        loadedFromJar = tryLoadBundledNative();
                    } catch (IOException | UnsatisfiedLinkError err) {
                        bundledError = err;
                    }
                }
                if (!loadedFromJar) {
                    try {
                        System.loadLibrary("rupdf_java");
                    } catch (UnsatisfiedLinkError err) {
                        if (bundledError != null) {
                            err.addSuppressed(bundledError);
                        }
                        throw err;
                    }
                }
            }
            nativeLoaded = true;
            NativeBridge.contextSetAntiAliasLevel(aaLevel);
            NativeBridge.contextSetIccEnabled(iccEnabled);
            initialized = true;
        }
    }

    private static boolean isAndroidRuntime() {
        String vm = System.getProperty("java.vm.name", "").toLowerCase(Locale.ROOT);
        String vendor = System.getProperty("java.vendor", "").toLowerCase(Locale.ROOT);
        return vm.contains("dalvik") || vendor.contains("android");
    }

    @FunctionalInterface
    interface StreamOpener {
        InputStream open() throws IOException;
    }

    private static boolean tryLoadBundledNative() throws IOException {
        String resourcePath = bundledNativeResourcePath();
        if (resourcePath == null) {
            return false;
        }
        if (Context.class.getResource(resourcePath) == null) {
            return false;
        }
        int slash = resourcePath.lastIndexOf('/');
        String libName = slash >= 0 ? resourcePath.substring(slash + 1) : resourcePath;
        Path cacheRoot = Path.of(System.getProperty("java.io.tmpdir"), "rupdf-native");
        Path extracted = extractToDeterministicCache(
                cacheRoot,
                bundledVersionTag(),
                libName,
                () -> Context.class.getResourceAsStream(resourcePath));
        if (extracted == null) {
            return false;
        }
        System.load(extracted.toAbsolutePath().toString());
        return true;
    }

    static String bundledVersionTag() {
        Package pkg = Context.class.getPackage();
        if (pkg != null) {
            String impl = pkg.getImplementationVersion();
            if (impl != null && !impl.isBlank()) {
                return impl;
            }
        }
        return "dev";
    }

    static Path extractToDeterministicCache(
            Path cacheRoot, String versionTag, String libName, byte[] nativeBytes)
            throws IOException {
        return extractToDeterministicCache(
                cacheRoot, versionTag, libName, () -> new ByteArrayInputStream(nativeBytes));
    }

    static Path extractToDeterministicCache(
            Path cacheRoot, String versionTag, String libName, StreamOpener opener)
            throws IOException {
        if (libName == null
                || libName.isBlank()
                || libName.contains("/")
                || libName.contains("\\")
                || libName.contains("..")) {
            throw new IllegalArgumentException("Invalid native library file name: " + libName);
        }

        MessageDigest digest = newSha256();
        long expectedLength = 0L;
        try (InputStream in = opener.open()) {
            if (in == null) {
                return null;
            }
            byte[] buf = new byte[STREAM_BUFFER_SIZE];
            int n;
            while ((n = in.read(buf)) >= 0) {
                if (n > 0) {
                    digest.update(buf, 0, n);
                    expectedLength += n;
                }
            }
        }
        byte[] expectedDigest = digest.digest();
        String sha16 = toHexPrefix(expectedDigest, 8);
        String safeVersion = sanitizeVersionTag(versionTag);

        Path cacheDir = cacheRoot.resolve(safeVersion + "-" + sha16);
        Path target = cacheDir.resolve(libName);
        if (hasMatchingContent(target, expectedLength, expectedDigest)) {
            return target;
        }

        Files.createDirectories(cacheDir);
        Path tmp = Files.createTempFile(cacheDir, "." + libName + ".", ".tmp");
        try {
            try (InputStream in = opener.open()) {
                if (in == null) {
                    return null;
                }
                Files.copy(in, tmp, StandardCopyOption.REPLACE_EXISTING);
            }
            try {
                Files.move(
                        tmp,
                        target,
                        StandardCopyOption.ATOMIC_MOVE,
                        StandardCopyOption.REPLACE_EXISTING);
            } catch (AtomicMoveNotSupportedException
                    | AccessDeniedException
                    | FileAlreadyExistsException moveErr) {
                if (hasMatchingContent(target, expectedLength, expectedDigest)) {
                    return target;
                }
                try {
                    Files.move(tmp, target, StandardCopyOption.REPLACE_EXISTING);
                } catch (IOException fallbackErr) {
                    if (hasMatchingContent(target, expectedLength, expectedDigest)) {
                        return target;
                    }
                    fallbackErr.addSuppressed(moveErr);
                    throw fallbackErr;
                }
            }
            return target;
        } finally {
            Files.deleteIfExists(tmp);
        }
    }

    private static boolean hasMatchingContent(
            Path path, long expectedLength, byte[] expectedDigest) {
        try {
            if (!Files.isRegularFile(path) || Files.size(path) != expectedLength) {
                return false;
            }
            MessageDigest digest = newSha256();
            try (InputStream in = Files.newInputStream(path)) {
                byte[] buf = new byte[STREAM_BUFFER_SIZE];
                int n;
                while ((n = in.read(buf)) >= 0) {
                    if (n > 0) {
                        digest.update(buf, 0, n);
                    }
                }
            }
            return MessageDigest.isEqual(digest.digest(), expectedDigest);
        } catch (IOException ignored) {
            return false;
        }
    }

    private static MessageDigest newSha256() {
        try {
            return MessageDigest.getInstance("SHA-256");
        } catch (NoSuchAlgorithmException err) {
            throw new AssertionError("SHA-256 MessageDigest must be available", err);
        }
    }

    private static String toHexPrefix(byte[] bytes, int byteCount) {
        int len = Math.min(bytes.length, byteCount);
        char[] hex = new char[len * 2];
        final char[] digits = "0123456789abcdef".toCharArray();
        for (int i = 0; i < len; i++) {
            int v = bytes[i] & 0xFF;
            hex[i * 2] = digits[v >>> 4];
            hex[i * 2 + 1] = digits[v & 0x0F];
        }
        return new String(hex);
    }

    private static String sanitizeVersionTag(String raw) {
        if (raw == null || raw.isBlank()) {
            return "dev";
        }
        StringBuilder sb = new StringBuilder(raw.length());
        for (int i = 0; i < raw.length(); i++) {
            char c = raw.charAt(i);
            if ((c >= 'a' && c <= 'z')
                    || (c >= 'A' && c <= 'Z')
                    || (c >= '0' && c <= '9')
                    || c == '.'
                    || c == '_'
                    || c == '-') {
                sb.append(c);
            } else {
                sb.append('_');
            }
        }
        String out = sb.toString();
        return out.equals(".") || out.equals("..") ? "dev" : out;
    }

    static String bundledNativeResourcePath() {
        String osName = System.getProperty("os.name", "").toLowerCase(Locale.ROOT);
        String osArch = System.getProperty("os.arch", "").toLowerCase(Locale.ROOT);

        final String osDir;
        final String libFile;
        if (osName.contains("win")) {
            osDir = "windows";
            libFile = "rupdf_java.dll";
        } else if (osName.contains("mac") || osName.contains("darwin")) {
            osDir = "macos";
            libFile = "librupdf_java.dylib";
        } else if (osName.contains("linux")) {
            osDir = "linux";
            libFile = "librupdf_java.so";
        } else {
            return null;
        }

        final String archDir;
        if (osArch.equals("amd64") || osArch.equals("x86_64") || osArch.equals("x64")) {
            archDir = "x86_64";
        } else if (osArch.equals("aarch64") || osArch.equals("arm64")) {
            archDir = "aarch64";
        } else if (osArch.equals("x86") || osArch.equals("i386") || osArch.equals("i486")
                || osArch.equals("i586") || osArch.equals("i686")) {
            archDir = "x86";
        } else if (osArch.startsWith("arm")) {
            archDir = "armv7";
        } else {
            return null;
        }

        return "/META-INF/native/" + osDir + "-" + archDir + "/" + libFile;
    }

    /** Returns {@code true} if the native library has been loaded. */
    public static boolean isInitialized() {
        return initialized;
    }

    /** Returns the RuPDF JNI binding version string. */
    public static String version() {
        init();
        return NativeBridge.version();
    }

    /** Returns the number of live native handles in the Rust handle registry. */
    public static long activeHandleCount() {
        init();
        return NativeBridge.activeHandleCount();
    }

    /** Sets the default anti-aliasing bits ({@code 0}..{@code 8}) in the Rust renderer. */
    public static void setAntiAliasLevel(int bits) {
        int clamped = Math.max(0, Math.min(8, bits));
        aaLevel = clamped;
        if (initialized) {
            NativeBridge.contextSetAntiAliasLevel(clamped);
        }
    }

    /** Returns the active anti-aliasing bits from the Rust renderer. */
    public static int getAntiAliasLevel() {
        if (initialized) {
            return NativeBridge.contextGetAntiAliasLevel();
        }
        return aaLevel;
    }

    /** Enables ICC color management in the Rust renderer. */
    public static void enableICC() {
        iccEnabled = true;
        if (initialized) {
            NativeBridge.contextSetIccEnabled(true);
        }
    }

    /** Disables ICC color management in the Rust renderer. */
    public static void disableICC() {
        iccEnabled = false;
        if (initialized) {
            NativeBridge.contextSetIccEnabled(false);
        }
    }

    /** Returns whether ICC color management is enabled in the Rust renderer. */
    public static boolean isICCEnabled() {
        if (initialized) {
            return NativeBridge.contextIsIccEnabled();
        }
        return iccEnabled;
    }

    /** No-op compatibility hook (RuPDF manages caches automatically). */
    public static void emptyStore() {
        // RuPDF manages immutable per-document resource caches automatically.
    }
}
