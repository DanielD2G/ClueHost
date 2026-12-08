package com.limelight.console;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.os.Handler;
import android.os.Looper;
import android.util.LruCache;

import com.limelight.LimeLog;
import com.limelight.binding.PlatformBinding;
import com.limelight.nativeapi.ConsoleSnapshot;
import com.limelight.nvstream.http.ComputerDetails;
import com.limelight.nvstream.http.NvApp;
import com.limelight.nvstream.http.NvHTTP;
import com.limelight.utils.ServerHelper;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;

/**
 * Wide hero artwork loader with bounded memory cache and disk cache under {@code cacheDir/heroart}.
 * Resolves wide hero art in priority order: in-memory cache, SteamGridDB cached hero file, disk-cached host hero,
 * then async {@link NvHTTP#getHeroArt(NvApp)} when the host source advertises {@code heroPath != null}.
 * Callers fall back seamlessly to focal-cropped box cover art while loading or when no wide hero exists.
 */
final class HeroArtLoader {
    private static final int MAX_HERO_WIDTH_PX = 1280;
    private static final int CACHE_MAX_BYTES = 24 * 1024 * 1024;

    private static final LruCache<String, Bitmap> MEMORY = new LruCache<String, Bitmap>(CACHE_MAX_BYTES) {
        @Override
        protected int sizeOf(String key, Bitmap value) {
            return Math.max(1, value.getAllocationByteCount());
        }
    };

    private static final ExecutorService WORKER = new ThreadPoolExecutor(0, 2, 30, TimeUnit.SECONDS,
            new LinkedBlockingQueue<>(), task -> {
                Thread t = new Thread(task, "hero-art-io");
                t.setDaemon(true);
                t.setPriority(Thread.NORM_PRIORITY - 1);
                return t;
            });

    private final Context context;
    private final String uniqueId;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Set<String> inFlight = ConcurrentHashMap.newKeySet();
    private final Set<String> missing = ConcurrentHashMap.newKeySet();

    HeroArtLoader(Context context, String uniqueId) {
        this.context = context.getApplicationContext();
        this.uniqueId = uniqueId;
    }

    /** Clears the shared decoded hero bitmap cache (for tests). */
    static void clearMemoryCache() {
        MEMORY.evictAll();
    }

    /** Cache key combining host identity, app asset key, and hero path version. */
    static String keyOf(ComputerDetails host, NvApp app, ConsoleSnapshot.Source source) {
        String hostId = host == null || host.uuid == null ? "local" : host.uuid;
        String appKey = app == null ? "" : app.getAssetCacheKey();
        String path = source == null || source.heroPath == null ? "" : Integer.toHexString(source.heroPath.hashCode());
        return hostId + ":" + appKey + ":" + path;
    }

    /** Returns an already-decoded hero bitmap from memory without doing I/O, or null. */
    Bitmap peek(ComputerDetails host, NvApp app, ConsoleSnapshot.Source source) {
        if (app == null) return null;
        Bitmap cached = MEMORY.get(keyOf(host, app, source));
        return cached != null && !cached.isRecycled() ? cached : null;
    }

    /**
     * Resolves wide hero art asynchronously (SteamGridDB cached hero first, then host {@code artwork.hero}
     * gated strictly on {@code source.heroPath != null}). Invokes {@code onReady} on the main thread only
     * if a crisp wide hero bitmap was loaded.
     */
    void load(ComputerDetails host, NvApp app, ConsoleSnapshot.Source source, Consumer<Bitmap> onReady) {
        if (app == null || onReady == null) return;
        String key = keyOf(host, app, source);
        Bitmap mem = MEMORY.get(key);
        if (mem != null && !mem.isRecycled()) {
            onReady.accept(mem);
            return;
        }
        boolean hasHostHero = host != null && source != null && source.heroPath != null && !source.heroPath.isEmpty();
        boolean checkInfoHero = GameInfo.coverWanted(context);
        if (!hasHostHero && !checkInfoHero) return;
        if (missing.contains(key) || !inFlight.add(key)) return;

        WORKER.execute(() -> {
            Bitmap loaded = null;
            try {
                if (checkInfoHero) {
                    File infoHero = GameInfo.get(context).cachedHero(GameInfo.Game.of(app));
                    if (infoHero != null) loaded = decodeBounded(infoHero);
                }
                if (loaded == null && hasHostHero) {
                    File disk = diskFile(host, app, source);
                    if (disk.isFile() && disk.length() > 0) {
                        loaded = decodeBounded(disk);
                    }
                    if (loaded == null) {
                        loaded = fetchHostHero(host, app, disk);
                    }
                }
                if (loaded != null) {
                    MEMORY.put(key, loaded);
                } else {
                    missing.add(key);
                }
            } catch (RuntimeException | OutOfMemoryError e) {
                LimeLog.warning("Hero art load failed: " + e.getClass().getSimpleName());
            } finally {
                inFlight.remove(key);
            }
            if (loaded != null) {
                final Bitmap ready = loaded;
                main.post(() -> onReady.accept(ready));
            }
        });
    }

    private File diskFile(ComputerDetails host, NvApp app, ConsoleSnapshot.Source source) {
        String hostDir = sanitize(host.uuid != null ? host.uuid : "host");
        String hash = sanitize(app.getAssetCacheKey() + "_" + Integer.toHexString(source.heroPath.hashCode()));
        return new File(new File(new File(context.getCacheDir(), "heroart"), hostDir), hash + ".img");
    }

    private Bitmap fetchHostHero(ComputerDetails host, NvApp app, File target) {
        if (host.activeAddress == null) return null;
        try {
            NvHTTP http = new NvHTTP(ServerHelper.getCurrentAddressFromComputer(host),
                    host.httpsPort, uniqueId, host.serverCert,
                    PlatformBinding.getCryptoProvider(context));
            try (InputStream in = http.getHeroArt(app)) {
                byte[] bytes = readBytes(in);
                if (bytes.length == 0) return null;
                writeAtomic(bytes, target);
                return decodeBounded(bytes);
            }
        } catch (IOException | RuntimeException | UnsatisfiedLinkError ignored) {
            return null;
        }
    }

    private static Bitmap decodeBounded(File file) {
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(file.getAbsolutePath(), bounds);
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null;
        BitmapFactory.Options opts = new BitmapFactory.Options();
        opts.inSampleSize = sampleSize(bounds.outWidth);
        return BitmapFactory.decodeFile(file.getAbsolutePath(), opts);
    }

    private static Bitmap decodeBounded(byte[] bytes) {
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        BitmapFactory.decodeByteArray(bytes, 0, bytes.length, bounds);
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null;
        BitmapFactory.Options opts = new BitmapFactory.Options();
        opts.inSampleSize = sampleSize(bounds.outWidth);
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.length, opts);
    }

    private static int sampleSize(int width) {
        int sample = 1;
        while (width / (sample * 2) >= MAX_HERO_WIDTH_PX) {
            sample *= 2;
        }
        return sample;
    }

    private static byte[] readBytes(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[16 * 1024];
        int n;
        while ((n = in.read(buf)) > 0) {
            out.write(buf, 0, n);
        }
        return out.toByteArray();
    }

    private static void writeAtomic(byte[] bytes, File target) {
        File tmp = null;
        try {
            File parent = target.getParentFile();
            if (parent != null && !parent.isDirectory() && !parent.mkdirs()) return;
            tmp = File.createTempFile("hero-", ".tmp", parent);
            try (FileOutputStream fos = new FileOutputStream(tmp)) {
                fos.write(bytes);
            }
            if (!tmp.renameTo(target)) {
                if (target.exists()) target.delete();
                tmp.renameTo(target);
            }
            tmp = null;
        } catch (IOException ignored) {
            // Disk cache failure is non-fatal; decoded bitmap still renders from memory.
        } finally {
            if (tmp != null) tmp.delete();
        }
    }

    private static String sanitize(String raw) {
        return raw.replaceAll("[^a-zA-Z0-9._-]", "_");
    }
}
