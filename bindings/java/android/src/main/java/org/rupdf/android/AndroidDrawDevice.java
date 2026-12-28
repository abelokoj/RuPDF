package org.rupdf.android;

import android.graphics.Bitmap;

import java.nio.ByteBuffer;

import org.rupdf.ColorSpace;
import org.rupdf.Cookie;
import org.rupdf.DisplayList;
import org.rupdf.DrawDevice;
import org.rupdf.Matrix;
import org.rupdf.Page;
import org.rupdf.Pixmap;
import org.rupdf.Rect;
import org.rupdf.RectI;

/**
 * Android {@link DrawDevice} bridging RuPDF rendering directly into an {@link android.graphics.Bitmap}
 * using a direct {@link ByteBuffer} transfer ({@code copyRgbaToDirectBuffer} ->
 * {@code Bitmap.copyPixelsFromBuffer}) with zero intermediate JVM heap array allocation.
 */
public class AndroidDrawDevice extends DrawDevice {
    private final Bitmap bitmap;
    private final Pixmap backingPixmap;
    private final boolean ownedPixmap;
    private ByteBuffer transferBuffer;
    private boolean flushed;

    public AndroidDrawDevice(Bitmap bitmap, int xOrigin, int yOrigin) {
        this(createBackingState(bitmap, xOrigin, yOrigin));
    }

    public AndroidDrawDevice(Bitmap bitmap) {
        this(bitmap, 0, 0);
    }

    /** Creates an {@link AndroidDrawDevice} backed by a new RGBA pixmap for {@code bitmap}. */
    public static AndroidDrawDevice create(Bitmap bitmap, int xOrigin, int yOrigin) {
        return new AndroidDrawDevice(bitmap, xOrigin, yOrigin);
    }

    private static final class BackingState {
        final Bitmap bitmap;
        final Pixmap backingPixmap;
        final long nativeHandle;

        BackingState(Bitmap bitmap, Pixmap backingPixmap, long nativeHandle) {
            this.bitmap = bitmap;
            this.backingPixmap = backingPixmap;
            this.nativeHandle = nativeHandle;
        }
    }

    private AndroidDrawDevice(BackingState state) {
        super(state.nativeHandle);
        this.bitmap = state.bitmap;
        this.backingPixmap = state.backingPixmap;
        this.ownedPixmap = true;
    }

    private static BackingState createBackingState(Bitmap bitmap, int xOrigin, int yOrigin) {
        if (bitmap == null) {
            throw new IllegalArgumentException("bitmap must not be null");
        }
        if (bitmap.getConfig() != Bitmap.Config.ARGB_8888) {
            throw new IllegalArgumentException("AndroidDrawDevice requires Bitmap.Config.ARGB_8888");
        }
        Pixmap pix = new Pixmap(ColorSpace.DeviceRGB, xOrigin, yOrigin, bitmap.getWidth(), bitmap.getHeight(), true);
        try {
            pix.clear(255);
            long handle = DrawDevice.createNativeHandle(pix);
            return new BackingState(bitmap, pix, handle);
        } catch (RuntimeException | Error e) {
            pix.close();
            throw e;
        }
    }

    /** Flushes rasterized pixels into the target {@link Bitmap} without closing this device. */
    public void flushToBitmap() {
        flush();
        int byteCount = bitmap.getWidth() * bitmap.getHeight() * 4;
        if (transferBuffer == null || transferBuffer.capacity() < byteCount) {
            transferBuffer = ByteBuffer.allocateDirect(byteCount);
        }
        transferBuffer.clear();
        backingPixmap.copyRgbaToDirectBuffer(transferBuffer);
        transferBuffer.rewind();
        bitmap.copyPixelsFromBuffer(transferBuffer);
        flushed = true;
    }

    @Override
    public void close() {
        try {
            if (isOpen() && !flushed) {
                flushToBitmap();
            }
        } finally {
            super.close();
            if (ownedPixmap) {
                backingPixmap.close();
            }
        }
    }

    /** Convenience helper: renders an entire {@link Page} at matrix {@code ctm} into a new {@link Bitmap}. */
    public static Bitmap drawPage(Page page, Matrix ctm, Cookie cookie) {
        Rect bounds = page.getBounds().transform(ctm != null ? ctm : Matrix.Identity());
        RectI ibounds = bounds.round();
        int w = Math.max(1, ibounds.width());
        int h = Math.max(1, ibounds.height());
        Bitmap bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
        try (AndroidDrawDevice dev = new AndroidDrawDevice(bmp, ibounds.x0, ibounds.y0)) {
            page.run(dev, ctm, true, cookie);
        }
        return bmp;
    }

    /** Convenience helper: renders a {@link Page} at {@code dpi} into a new {@link Bitmap}. */
    public static Bitmap drawPage(Page page, float dpi) {
        float scale = dpi / 72.0f;
        return drawPage(page, Matrix.Scale(scale), null);
    }

    /** Convenience helper: renders a tile of a {@link DisplayList} into a new {@link Bitmap}. */
    public static Bitmap drawDisplayList(DisplayList list, Matrix ctm, RectI tileBounds, Cookie cookie) {
        int w = Math.max(1, tileBounds.width());
        int h = Math.max(1, tileBounds.height());
        Bitmap bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
        try (AndroidDrawDevice dev = new AndroidDrawDevice(bmp, tileBounds.x0, tileBounds.y0)) {
            list.run(dev, ctm, cookie);
        }
        return bmp;
    }

    /** Returns an affine matrix scaling {@code page} to fit inside {@code (fitWidth, fitHeight)} pixels. */
    public static Matrix fitPage(Page page, int fitWidth, int fitHeight) {
        Rect bbox = page.getBounds();
        float scaleX = fitWidth / Math.max(1.0f, bbox.width());
        float scaleY = fitHeight / Math.max(1.0f, bbox.height());
        float scale = Math.min(scaleX, scaleY);
        return Matrix.Scale(scale);
    }
}
