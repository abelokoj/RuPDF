package org.rupdf;

import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.Locale;

/**
 * Native library initialization and global RuPDF runtime configuration.
 *
 * <p>RuPDF's Rust core is completely thread-safe and requires no thread-local context pinning.
 * {@code Context} handles native library loading (including automatic extraction of the
 * platform-matching native binary bundled under {@code META-INF/native/} inside the JAR),
 * version inspection, anti-aliasing defaults, ICC color-management configuration, and
 * handle-leak diagnostics.
 */
public final class Context {
    private static final Object INIT_LOCK = new Object();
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
     *   <li>Bundled platform library under {@code /META-INF/native/<os>-<arch>/} extracted to a
     *       temporary file (skipped on Android, which loads JNI libraries from the APK).</li>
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

    private static boolean tryLoadBundledNative() throws IOException {
        String resourcePath = bundledNativeResourcePath();
        if (resourcePath == null) {
            return false;
        }
        try (InputStream in = Context.class.getResourceAsStream(resourcePath)) {
            if (in == null) {
                return false;
            }
            int dot = resourcePath.lastIndexOf('.');
            String suffix = dot >= 0 ? resourcePath.substring(dot) : ".lib";
            Path extracted = Files.createTempFile("rupdf_java-", suffix);
            extracted.toFile().deleteOnExit();
            Files.copy(in, extracted, StandardCopyOption.REPLACE_EXISTING);
            System.load(extracted.toAbsolutePath().toString());
            return true;
        }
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
