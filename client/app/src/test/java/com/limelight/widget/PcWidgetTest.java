/**
 * Unit and Robolectric tests for Nightjar's Android Home Screen PC widget configuration,
 * intent routing (Wake, Open Library, Quick Launch), and cleanup lifecycle.
 */
package com.limelight.widget;

import android.app.Activity;
import android.app.Application;
import android.appwidget.AppWidgetManager;
import android.content.Context;
import android.content.Intent;
import android.widget.RemoteViews;

import com.limelight.AppView;
import com.limelight.Game;
import com.limelight.R;
import com.limelight.ShortcutTrampoline;

import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;

import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 33, application = Application.class)
public class PcWidgetTest {
    private Context context;

    @Before
    public void setUp() {
        context = RuntimeEnvironment.getApplication();
        context.getSharedPreferences(PcWidgetProvider.PREFS_NAME, Context.MODE_PRIVATE).edit().clear().commit();
    }

    @After
    public void tearDown() {
        context.getSharedPreferences(PcWidgetProvider.PREFS_NAME, Context.MODE_PRIVATE).edit().clear().commit();
    }

    @Test
    public void widgetConfigPersistsAndDeletesOnWidgetRemoval() {
        PcWidgetProvider.WidgetConfig cfg = new PcWidgetProvider.WidgetConfig(
                42, "11111111-2222-3333-4444-555555555555", "Gaming Rig",
                "1001", "app-uuid-1", "Cyberpunk 2077");
        PcWidgetProvider.saveConfig(context, cfg);

        PcWidgetProvider.WidgetConfig loaded = PcWidgetProvider.loadConfig(context, 42);
        assertNotNull(loaded);
        assertEquals("11111111-2222-3333-4444-555555555555", loaded.computerUuid);
        assertEquals("Gaming Rig", loaded.computerName);
        assertEquals("1001", loaded.quickAppId);
        assertEquals("app-uuid-1", loaded.quickAppUuid);
        assertEquals("Cyberpunk 2077", loaded.quickAppName);
        assertTrue(loaded.hasQuickApp());

        new PcWidgetProvider().onDeleted(context, new int[]{42});
        assertNull(PcWidgetProvider.loadConfig(context, 42));
    }

    @Test
    public void widgetIntentsRouteToTrampolineAndWakeReceiver() {
        PcWidgetProvider.WidgetConfig withApp = new PcWidgetProvider.WidgetConfig(
                7, "11111111-2222-3333-4444-555555555555", "Living Room PC",
                "55", "uuid-game", "Elden Ring");
        Intent libIntent = PcWidgetProvider.buildOpenLibraryIntent(context, withApp);
        assertEquals(ShortcutTrampoline.class.getName(), libIntent.getComponent().getClassName());
        assertEquals(withApp.computerUuid, libIntent.getStringExtra(AppView.UUID_EXTRA));
        assertEquals(withApp.computerName, libIntent.getStringExtra(AppView.NAME_EXTRA));
        assertNull(libIntent.getStringExtra(Game.EXTRA_APP_ID));

        Intent launchIntent = PcWidgetProvider.buildQuickLaunchIntent(context, withApp);
        assertEquals(ShortcutTrampoline.class.getName(), launchIntent.getComponent().getClassName());
        assertEquals("55", launchIntent.getStringExtra(Game.EXTRA_APP_ID));
        assertEquals("uuid-game", launchIntent.getStringExtra(Game.EXTRA_APP_UUID));
        assertEquals("Elden Ring", launchIntent.getStringExtra(Game.EXTRA_APP_NAME));

        PcWidgetProvider.WidgetConfig noApp = new PcWidgetProvider.WidgetConfig(
                8, "11111111-2222-3333-4444-555555555555", "Desk PC", null, null, null);
        assertFalse(noApp.hasQuickApp());
        Intent fallbackLaunch = PcWidgetProvider.buildQuickLaunchIntent(context, noApp);
        assertEquals(noApp.computerUuid, fallbackLaunch.getStringExtra(AppView.UUID_EXTRA));
        assertNull(fallbackLaunch.getStringExtra(Game.EXTRA_APP_ID));

        Intent wakeIntent = PcWidgetProvider.buildWakeIntent(context, 7, withApp.computerUuid, withApp.computerName);
        assertEquals(PcWidgetProvider.ACTION_WAKE_PC, wakeIntent.getAction());
        assertEquals(PcWidgetProvider.class.getName(), wakeIntent.getComponent().getClassName());
        assertEquals(withApp.computerUuid, wakeIntent.getStringExtra(PcWidgetProvider.EXTRA_COMPUTER_UUID));
        assertEquals(withApp.computerName, wakeIntent.getStringExtra(PcWidgetProvider.EXTRA_COMPUTER_NAME));
    }

    @Test
    public void remoteViewsSelectUnconfiguredAndConfiguredLayouts() {
        RemoteViews unconfigured = PcWidgetProvider.buildRemoteViews(context, 1, null);
        assertEquals(R.layout.widget_pc_unconfigured, unconfigured.getLayoutId());

        PcWidgetProvider.WidgetConfig cfg = new PcWidgetProvider.WidgetConfig(
                2, "11111111-2222-3333-4444-555555555555", "Rig", null, null, null);
        RemoteViews configured = PcWidgetProvider.buildRemoteViews(context, 2, cfg);
        assertEquals(R.layout.widget_pc_card, configured.getLayoutId());
    }

    @Test
    public void configurationActivityFinishesCanceledWithoutValidWidgetId() {
        Intent invalid = new Intent(context, WidgetConfigurationActivity.class);
        WidgetConfigurationActivity activity = Robolectric.buildActivity(
                WidgetConfigurationActivity.class, invalid).create().get();
        assertTrue(activity.isFinishing());
        assertEquals(Activity.RESULT_CANCELED, shadowOf(activity).getResultCode());
    }

    @Test
    public void providerHandlesNullAndMalformedBroadcastsSafely() {
        PcWidgetProvider provider = new PcWidgetProvider();
        provider.onReceive(context, null);
        provider.onReceive(context, new Intent(PcWidgetProvider.ACTION_WAKE_PC));
        provider.onReceive(context, new Intent(PcWidgetProvider.ACTION_REFRESH_WIDGET)
                .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID));
    }
}
