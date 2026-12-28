package org.rupdf;

/**
 * Native library initialization and global RuPDF runtime configuration.
 *
 * <p>RuPDF's Rust core is completely thread-safe and requires no thread-local context pinning.
 * {@code Context} handles native library loading, version inspection, anti-aliasing defaults,
 * ICC color-management configuration, and handle-leak diagnostics.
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
     * <p>Applications may override the library path via system property {@code rupdf.library.path}.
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
                System.loadLibrary("rupdf_java");
            }
            nativeLoaded = true;
            NativeBridge.contextSetAntiAliasLevel(aaLevel);
            NativeBridge.contextSetIccEnabled(iccEnabled);
            initialized = true;
        }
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
