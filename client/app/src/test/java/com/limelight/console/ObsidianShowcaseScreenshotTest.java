package com.limelight.console;

import static com.limelight.console.HomeLibraryRowsTest.game;
import static com.limelight.nativeapi.NativeApiFixtures.library;
import static com.limelight.nativeapi.NativeApiFixtures.nativeHost;
import static com.limelight.nativeapi.NativeApiFixtures.ok;
import static org.junit.Assert.assertTrue;
import static org.robolectric.Shadows.shadowOf;

import android.app.Application;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RadialGradient;
import android.graphics.Shader;
import android.os.Build;
import android.os.Looper;
import android.preference.PreferenceManager;
import android.view.View;

import com.limelight.PcViewLifecycleTest;
import com.limelight.R;
import com.limelight.computers.ComputerManagerListener;
import com.limelight.computers.ComputerManagerService;
import com.limelight.grid.assets.CachedAppAssetLoader;
import com.limelight.grid.assets.MemoryAssetLoader;
import com.limelight.grid.assets.ScaledBitmap;
import com.limelight.nativeapi.ConsoleRepository;
import com.limelight.nativeapi.ConsoleSnapshot;
import com.limelight.nativeapi.NativeApiFixtures;
import com.limelight.nvstream.http.ComputerDetails;
import com.limelight.nvstream.http.HostCapabilities;
import com.limelight.preferences.GlPreferences;
import com.limelight.preferences.StreamSettings;
import com.limelight.ui.BackdropView;
import com.limelight.ui.HeroStageView;
import com.limelight.ui.ScreenShots;
import com.limelight.ui.ShellBar;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.After;
import org.junit.Assume;
import org.junit.Before;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.annotation.Config;
import org.robolectric.annotation.GraphicsMode;
import org.robolectric.util.ReflectionHelpers;

import java.io.File;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.concurrent.AbstractExecutorService;
import java.util.concurrent.Executor;
import java.util.concurrent.TimeUnit;

/**
 * Renders native Skia PNG previews of the upgraded Obsidian Ruby Android screens into {@code NIGHTJAR_PREVIEW_OUTPUT}:
 * Portrait Home, Landscape Home, Library with inverted-white Platform popover, Game Detail with IGDB rating rings,
 * and Settings with liquid-glass Search pill.
 */
@RunWith(RobolectricTestRunner.class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = 34, application = Application.class, shadows = PcViewLifecycleTest.NoNativeMoonBridge.class,
        instrumentedPackages = "com.limelight.nvstream.jni", qualifiers = "w412dp-h915dp-port-night-xhdpi")
public class ObsidianShowcaseScreenshotTest {
    private static final String[][] SAMPLE_GAMES = {
            {"Cyberpunk 2077", "steam"},
            {"Hades II", "steam"},
            {"Alan Wake 2", "epic"},
            {"Forza Horizon 5", "microsoft"},
            {"Ghost of Tsushima", "playstation"},
            {"Baldur's Gate 3", "gog"},
            {"Hollow Knight", "steam"},
            {"Star Wars Jedi: Survivor", "ea"},
            {"Assassin's Creed Mirage", "ubisoft"},
            {"Diablo IV", "battlenet"},
            {"Elden Ring", "steam"},
            {"Celeste", "playnite"},
    };

    private static final class Direct extends AbstractExecutorService {
        private boolean shut;
        @Override public void shutdown() { shut = true; }
        @Override public List<Runnable> shutdownNow() { shut = true; return new ArrayList<>(); }
        @Override public boolean isShutdown() { return shut; }
        @Override public boolean isTerminated() { return shut; }
        @Override public boolean awaitTermination(long timeout, TimeUnit unit) { return true; }
        @Override public void execute(Runnable command) { command.run(); }
    }

    @Rule public TemporaryFolder temporary = new TemporaryFolder();

    private Context context;
    private ConsoleRig rig;
    private CoverLoaders covers;

    @Before
    public void setUp() throws Exception {
        context = RuntimeEnvironment.getApplication();
        PreferenceManager.getDefaultSharedPreferences(context).edit().clear().commit();
        GlPreferences gl = GlPreferences.readPreferences(context);
        gl.savedFingerprint = Build.FINGERPRINT;
        gl.glRenderer = "Skia Showcase";
        gl.writePreferences();
        rig = new ConsoleRig(temporary.newFolder());
    }

    @After
    public void tearDown() {
        if (covers != null) covers.release();
        new MemoryAssetLoader().clearCache();
        HeroArtLoader.clearMemoryCache();
        AllGamesScreenTest.repository = null;
        rig.close();
        PreferenceManager.getDefaultSharedPreferences(context).edit().clear().commit();
    }

    private static File outputDir() {
        String output = System.getenv("NIGHTJAR_PREVIEW_OUTPUT");
        Assume.assumeTrue("set NIGHTJAR_PREVIEW_OUTPUT to capture showcase PNGs", output != null && !output.isBlank());
        File dir = new File(output);
        assertTrue(dir.isDirectory() || dir.mkdirs());
        return dir;
    }

    private static Bitmap richArt(int index, int w, int h) {
        Bitmap bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
        Canvas c = new Canvas(bmp);
        float hue = (index * 37f + 195f) % 360f;
        int top = hsv(hue, 0.72f, 0.34f);
        int mid = hsv((hue + 28f) % 360f, 0.78f, 0.56f);
        int bot = hsv((hue + 340f) % 360f, 0.65f, 0.14f);
        Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        p.setShader(new LinearGradient(0, 0, w * 0.6f, h, new int[] {top, mid, bot},
                new float[] {0f, 0.52f, 1f}, Shader.TileMode.CLAMP));
        c.drawRect(0, 0, w, h, p);

        // Luminous horizon sun/nebula accent for sharp key-art contrast testing.
        p.setShader(new RadialGradient(w * 0.68f, h * 0.30f, Math.min(w, h) * 0.55f,
                new int[] {hsv((hue + 45f) % 360f, 0.45f, 0.98f), 0x00000000}, null, Shader.TileMode.CLAMP));
        c.drawRect(0, 0, w, h, p);

        // Crisp geometric mountain / skyline silhouette to verify sharp non-blurred hero detail.
        p.setShader(null);
        p.setColor(hsv((hue + 10f) % 360f, 0.55f, 0.10f));
        Path ridge = new Path();
        ridge.moveTo(0, h);
        ridge.lineTo(0, h * 0.68f);
        ridge.lineTo(w * 0.22f, h * 0.48f);
        ridge.lineTo(w * 0.42f, h * 0.62f);
        ridge.lineTo(w * 0.64f, h * 0.38f);
        ridge.lineTo(w * 0.86f, h * 0.56f);
        ridge.lineTo(w, h * 0.46f);
        ridge.lineTo(w, h);
        ridge.close();
        c.drawPath(ridge, p);

        // Bright rim highlight on peak edge.
        p.setStyle(Paint.Style.STROKE);
        p.setStrokeWidth(Math.max(2f, w * 0.008f));
        p.setColor(hsv((hue + 50f) % 360f, 0.35f, 0.96f));
        c.drawLine(w * 0.42f, h * 0.62f, w * 0.64f, h * 0.38f, p);
        c.drawLine(w * 0.64f, h * 0.38f, w * 0.86f, h * 0.56f, p);
        return bmp;
    }

    private static int hsv(float h, float s, float v) {
        return Color.HSVToColor(new float[] {h, s, v});
    }

    private static String sampleGameJson(int index, long lastPlayedSec) {
        int appId = index + 1;
        String installId = "tower-g" + index;
        String store = SAMPLE_GAMES[index][1];
        String storeName = "playstation".equals(store) ? ",\"name\":\"PlayStation\"" : "";
        return "{\"install_id\":\"" + installId + "\",\"app_id\":" + appId
                + ",\"title\":\"" + SAMPLE_GAMES[index][0] + "\",\"game_id\":\"g" + appId + "\",\"installed\":true"
                + ",\"hdr_supported\":" + (index < 4)
                + ",\"store\":{\"source\":\"" + store + "\",\"id\":\"" + (1000 + index) + "\"" + storeName + "}"
                + ",\"artwork\":{\"cover\":\"/api/native/v1/cover/" + installId + "\",\"version\":\"v1\"}"
                + (lastPlayedSec > 0 ? ",\"last_played\":" + lastPlayedSec : "")
                + ",\"running\":false}";
    }

    private ComputerDetails populateHome(HomeHeroStageTest.Home home) throws Exception {
        BackdropView backdrop = home.findViewById(R.id.home_backdrop);
        HeroStageView stage = (HeroStageView) backdrop.getChildAt(backdrop.getChildCount() - 1);
        stage.setWorker(Runnable::run);
        ReflectionHelpers.setField(backdrop, "executor", (Executor) Runnable::run);

        ComputerDetails tower = nativeHost("tower", "Gaming Rig", true);
        tower.caps = HostCapabilities.UNKNOWN;
        HostFeed feed = ReflectionHelpers.getField(home, "feed");
        ReflectionHelpers.setField(feed, "binder", binderFor(tower, null));
        feed.update(tower);

        long nowSec = System.currentTimeMillis() / 1000L;
        String[] entries = new String[SAMPLE_GAMES.length];
        for (int i = 0; i < SAMPLE_GAMES.length; i++) {
            long played = i < 5 ? nowSec - (i + 1) * 3600L : 0L;
            entries[i] = sampleGameJson(i, played);
        }
        rig.transport.reply("tower", "library", ok(library("r1", entries)));
        rig.transport.reply("tower", "session", ok(NativeApiFixtures.IDLE));
        ConsoleSnapshot snapshot = rig.repository.refresh(
                Collections.singletonList(nativeHost("tower", "Gaming Rig", true)));
        ReflectionHelpers.setField(home, "shownSnapshot", snapshot);
        HomeModel model = HomeModel.of(snapshot, new HashSet<>(Collections.singletonList("tower")));

        MemoryAssetLoader memory = new MemoryAssetLoader();
        int idx = 0;
        for (HomeModel.GameCard card : model.allGames) {
            memory.populateCache(
                    new CachedAppAssetLoader.LoaderTuple(tower, CoverLoaders.appOf(card.title, card.appId, card.source)),
                    new ScaledBitmap(300, 450, richArt(idx++, 300, 450)));
        }
        covers = new CoverLoaders(home, "unique", 120);
        ReflectionHelpers.setField(home, "covers", covers);
        ConsoleHomeAdapter shelves = ReflectionHelpers.getField(home, "shelves");
        shelves.setCovers(covers);
        shelves.submit(model);
        home.findViewById(R.id.console_loading).setVisibility(View.GONE);
        settle(home);
        stage.show(richArt(0, 960, 540), false);
        settle(home);
        return tower;
    }

    private static ComputerManagerService.ComputerManagerBinder binderFor(ComputerDetails tower, String uniqueId) {
        return new ComputerManagerService().new ComputerManagerBinder() {
            @Override public boolean isPersistent() { return false; }
            @Override public void startPolling(ComputerManagerListener listener) { }
            @Override public void stopPolling() { }
            @Override public void invalidateStateForComputer(String uuid) { }
            @Override public String getUniqueId() { return uniqueId; }
            @Override public ComputerDetails getComputer(String uuid) { return "tower".equals(uuid) ? tower : null; }
            @Override public void waitForPollingStopped() { }
        };
    }

    private static void settle(android.app.Activity activity) {
        View root = activity.getWindow().getDecorView();
        int w = activity.getResources().getDisplayMetrics().widthPixels;
        int h = activity.getResources().getDisplayMetrics().heightPixels;
        for (int i = 0; i < 3; i++) {
            root.measure(View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY));
            root.layout(0, 0, w, h);
            root.getViewTreeObserver().dispatchOnGlobalLayout();
            shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(250));
        }
    }

    @Test
    @Config(qualifiers = "w412dp-h915dp-port-night-xhdpi")
    public void capturePortraitHome() throws Exception {
        File dir = outputDir();
        ActivityController<HomeHeroStageTest.Home> controller =
                Robolectric.buildActivity(HomeHeroStageTest.Home.class).setup().visible();
        try {
            HomeHeroStageTest.Home home = controller.get();
            populateHome(home);
            ScreenShots.capture(home, home.getResources().getDisplayMetrics().widthPixels,
                    home.getResources().getDisplayMetrics().heightPixels, new File(dir, "portrait_home.png"));
        } finally {
            controller.pause().stop().destroy();
        }
    }

    @Test
    @Config(qualifiers = "w891dp-h411dp-land-night-xxhdpi")
    public void captureLandscapeHome() throws Exception {
        File dir = outputDir();
        ActivityController<HomeHeroStageTest.Home> controller =
                Robolectric.buildActivity(HomeHeroStageTest.Home.class).setup().visible();
        try {
            HomeHeroStageTest.Home home = controller.get();
            populateHome(home);
            ScreenShots.capture(home, home.getResources().getDisplayMetrics().widthPixels,
                    home.getResources().getDisplayMetrics().heightPixels, new File(dir, "landscape_home.png"));
        } finally {
            controller.pause().stop().destroy();
        }
    }

    @Test
    @Config(qualifiers = "w412dp-h915dp-port-night-xhdpi")
    public void captureLibraryWithInvertedPlatformPopover() throws Exception {
        File dir = outputDir();
        ComputerDetails tower = nativeHost("tower", "Gaming Rig", true);
        rig.transport.reply("tower", "capabilities", ok("{\"api_version\":1,\"features\":[\"library\"],"
                + "\"permissions\":{\"list\":true,\"view\":true,\"launch\":true}}"));
        rig.transport.reply("tower", "session", ok(NativeApiFixtures.IDLE));
        String[] entries = new String[SAMPLE_GAMES.length];
        for (int i = 0; i < SAMPLE_GAMES.length; i++) {
            entries[i] = sampleGameJson(i, 0L);
        }
        rig.transport.reply("tower", "library", ok(library("t1", entries)));
        ConsoleSnapshot snapshot = rig.repository.refresh(Collections.singletonList(tower));
        HomeModel model = HomeModel.of(snapshot, new HashSet<>(Collections.singletonList("tower")));
        MemoryAssetLoader memory = new MemoryAssetLoader();
        int idx = 0;
        for (HomeModel.GameCard card : model.allGames) {
            memory.populateCache(
                    new CachedAppAssetLoader.LoaderTuple(tower, CoverLoaders.appOf(card.title, card.appId, card.source)),
                    new ScaledBitmap(300, 450, richArt(idx++, 300, 450)));
        }
        AllGamesScreenTest.repository = rig.repository;
        ActivityController<AllGamesScreenTest.Grid> controller =
                Robolectric.buildActivity(AllGamesScreenTest.Grid.class).create();
        try {
            AllGamesScreenTest.Grid grid = controller.get();
            ReflectionHelpers.setField(grid, "worker", new Direct());
            HostFeed feed = ReflectionHelpers.getField(grid, "feed");
            ReflectionHelpers.setField(feed, "binder", binderFor(tower, "unique"));
            feed.update(tower);
            controller.start().resume().visible();
            settle(grid);
            grid.openPlatformPopover();
            settle(grid);
            ScreenShots.capture(grid, grid.getResources().getDisplayMetrics().widthPixels,
                    grid.getResources().getDisplayMetrics().heightPixels, new File(dir, "library_popover.png"));
        } finally {
            controller.pause().stop().destroy();
        }
    }

    @Test
    @Config(qualifiers = "w412dp-h1180dp-port-night-xhdpi")
    public void captureGameDetailWithIgdbRatingRings() throws Exception {
        File dir = outputDir();
        ComputerDetails tower = nativeHost("tower", "Gaming Rig", true);
        rig.transport.reply("tower", "library", ok(library("d1",
                "{\"install_id\":\"g1\",\"app_id\":11,\"title\":\"Cyberpunk 2077\",\"installed\":true,"
                        + "\"hdr_supported\":true,\"store\":{\"source\":\"steam\",\"id\":\"1091500\"},"
                        + "\"artwork\":{\"cover\":\"/api/native/v1/cover/g1\",\"version\":\"v1\"}}")));
        rig.transport.reply("tower", "session", ok(NativeApiFixtures.IDLE));
        ConsoleSnapshot snapshot = rig.repository.refresh(Collections.singletonList(tower));
        GameDetailModel model = GameDetailModel.of(snapshot, "tower", 11, "Cyberpunk 2077",
                "Gaming Rig", true, true, true);
        MemoryAssetLoader memory = new MemoryAssetLoader();
        memory.populateCache(
                new CachedAppAssetLoader.LoaderTuple(tower, CoverLoaders.appOf(model.title, model.appId, model.source)),
                new ScaledBitmap(300, 450, richArt(0, 300, 450)));

        Intent intent = new Intent(context, GameDetailShellTest.Detail.class)
                .putExtra(GameDetailActivity.EXTRA_HOST_UUID, "tower")
                .putExtra(GameDetailActivity.EXTRA_APP_ID, 11)
                .putExtra(GameDetailActivity.EXTRA_TITLE, "Cyberpunk 2077")
                .putExtra(GameDetailActivity.EXTRA_HOST_NAME, "Gaming Rig");
        ActivityController<GameDetailShellTest.Detail> controller =
                Robolectric.buildActivity(GameDetailShellTest.Detail.class, intent).setup().visible();
        try {
            GameDetailShellTest.Detail detail = controller.get();
            covers = new CoverLoaders(detail, "unique", 200);
            ReflectionHelpers.setField(detail, "covers", covers);
            HeroStageView stage = detail.heroStageForTest();
            stage.setWorker(Runnable::run);
            detail.render(model, tower);
            stage.show(richArt(0, 960, 540), false);
            JSONObject facts = new JSONObject()
                    .put("summary", "An open-world action-adventure RPG set in Night City, a megalopolis obsessed with power, glamour, and body modification.")
                    .put("rating", 87.6)
                    .put("rating_count", 394200)
                    .put("aggregated_rating", 84.0)
                    .put("aggregated_rating_count", 142)
                    .put("release_year", 2020)
                    .put("publisher", "CD PROJEKT RED")
                    .put("genres", new JSONArray().put("Role-playing (RPG)").put("Shooter"))
                    .put("themes", new JSONArray().put("Action").put("Science fiction"));
            detail.bindFactsForTest(facts);
            settle(detail);
            ScreenShots.capture(detail, detail.getResources().getDisplayMetrics().widthPixels,
                    detail.getResources().getDisplayMetrics().heightPixels, new File(dir, "game_detail.png"));
        } finally {
            controller.pause().stop().destroy();
        }
    }

    @Test
    @Config(qualifiers = "w412dp-h915dp-port-night-xhdpi")
    public void captureSettingsWithLiquidGlassSearch() throws Exception {
        File dir = outputDir();
        File directory = new File(context.getFilesDir(), "console-library");
        assertTrue(directory.isDirectory() || directory.mkdirs());
        java.nio.file.Files.write(new File(directory, "tower.json").toPath(),
                "{\"fetched_ms\":1,\"library\":{\"revision\":\"r1\",\"games\":[{\"install_id\":\"i1\",\"app_id\":1,\"title\":\"Cyberpunk 2077\"}]}}"
                        .getBytes(java.nio.charset.StandardCharsets.UTF_8));
        Intent intent = new Intent(context, StreamSettings.class)
                .putExtra(ShellBar.EXTRA_FROM_SHELL, true);
        ActivityController<StreamSettings> controller =
                Robolectric.buildActivity(StreamSettings.class, intent).setup().visible();
        try {
            StreamSettings settings = controller.get();
            settle(settings);
            View searchBtn = settings.findViewById(R.id.settings_search_button);
            if (searchBtn != null) searchBtn.performClick();
            settle(settings);
            ScreenShots.capture(settings, settings.getResources().getDisplayMetrics().widthPixels,
                    settings.getResources().getDisplayMetrics().heightPixels, new File(dir, "settings.png"));
        } finally {
            controller.pause().stop().destroy();
        }
    }
}
