package com.limelight.binding.video;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import android.app.Application;
import android.content.Context;
import android.hardware.display.DisplayManager;
import android.view.Display;

import com.limelight.R;

import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;

/**
 * The Stream Doctor's refresh-drop prompt: it fires from the monitor's settled diagnosis, once for a drop that keeps
 * being polled, never for a screen that holds or sits above the vote, and carries the OEM steps only for a high-refresh
 * screen held near 60 Hz.
 */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 34, application = Application.class, shadows = RefreshSwitchMonitorTest.FakePanel.class)
public class RefreshDropPromptTest {
    private static final long SETTLE = RefreshSwitchDiagnosis.Watcher.SETTLE_MS;
    private final Context context = RuntimeEnvironment.getApplication();
    private Display display;

    @Before public void panel() {
        display = ((DisplayManager) context.getSystemService(Context.DISPLAY_SERVICE)).getDisplay(0);
        RefreshSwitchMonitorTest.FakePanel.set(mode(1, 60f, 90f, 120f), mode(1, 60f, 90f, 120f),
                mode(2, 90f, 60f, 120f), mode(3, 120f, 60f, 90f));
    }

    @After public void reset() {
        RefreshSwitchMonitorTest.FakePanel.clear();
    }

    @Test public void aDiagnosedDropPromptsOnceAndAStableScreenNeverDoes() {
        RefreshSwitchMonitor monitor = new RefreshSwitchMonitor(context);
        RefreshDropPrompt prompt = new RefreshDropPrompt();
        assertNull(monitor.poll(0, display, 120f, false));
        assertFalse("nothing diagnosed before the settle time", prompt.fires(monitor.lastSettled()));
        assertNull(monitor.poll(SETTLE - 1, display, 120f, false));
        assertFalse("still nothing diagnosed", prompt.fires(monitor.lastSettled()));

        assertNotNull(monitor.poll(SETTLE, display, 120f, false));
        RefreshSwitchDiagnosis.Result dropped = monitor.lastSettled();
        assertNotNull("120 Hz asked, 60 Hz shown", dropped);
        assertTrue(prompt.fires(dropped));
        assertFalse("the same drop is announced once", prompt.fires(dropped));
        assertNotNull(monitor.poll(SETTLE + 1_000, display, 120f, false));
        assertFalse("a later poll of the same drop is not another", prompt.fires(monitor.lastSettled()));

        RefreshSwitchMonitorTest.FakePanel.setActive(mode(3, 120f, 60f, 90f));
        assertNull("the screen follows now", monitor.poll(SETTLE + 2_000, display, 120f, false));
        assertNull(monitor.lastSettled());
        assertFalse("a stable screen never prompts", new RefreshDropPrompt().fires(monitor.lastSettled()));
    }

    @Test public void aScreenAtOrAboveTheVoteIsNotADrop() {
        RefreshDropPrompt prompt = new RefreshDropPrompt();
        assertFalse("a higher screen is not a drop", prompt.fires(result(60f, 90f)));
        assertFalse("the vote itself is no drop", prompt.fires(result(120f, 120f)));
        assertFalse("no diagnosis, no prompt", prompt.fires(null));
        assertTrue("a screen below the vote is a drop", prompt.fires(result(120f, 90f)));
        prompt.reset();
        assertTrue("a high-refresh screen held at 60 Hz is a drop", prompt.fires(result(120f, 60f)));
    }

    @Test public void aNewStreamArmsThePromptAgain() {
        RefreshDropPrompt prompt = new RefreshDropPrompt();
        assertTrue(prompt.fires(result(120f, 60f)));
        assertFalse(prompt.fires(result(144f, 60f)));
        prompt.reset();
        assertTrue("a reconnect may announce a drop again", prompt.fires(result(144f, 60f)));
    }

    @Test public void theOemStepsComeOnlyWithAHighRefreshScreenHeldNearSixty() {
        RefreshSwitchDiagnosis.Result clamped = result(120f, 60f);
        String hint = RefreshDropPrompt.oemHint(clamped, 35, "vivo", "iQOO");
        assertNotNull("OriginOS is named", hint);
        assertTrue(hint.contains("OriginOS"));

        assertNull("a 60 Hz stream is not a high-refresh clamp", RefreshDropPrompt.oemHint(result(60f, 30f), 35,
                "vivo", "iQOO"));
        assertNull("a drop to 90 Hz is not a 60 Hz clamp", RefreshDropPrompt.oemHint(result(120f, 90f), 35,
                "vivo", "iQOO"));
        assertNull("a screen with no high-refresh mode has no OEM steps",
                RefreshDropPrompt.oemHint(screenOfOnly(120f, 60f), 35, "vivo", "iQOO"));
        assertNull("battery saver names its own limit",
                RefreshDropPrompt.oemHint(because(RefreshSwitchDiagnosis.Cause.BATTERY_SAVER, 120f, 60f),
                        35, "vivo", "iQOO"));
        assertNull("no diagnosis, no steps", RefreshDropPrompt.oemHint(null, 35, "vivo", "iQOO"));
    }

    @Test public void thePromptCarriesTheDiagnosisAndTheOemSteps() {
        RefreshSwitchDiagnosis.Result settled = new RefreshSwitchDiagnosis.Result(
                RefreshSwitchDiagnosis.Cause.NEEDS_MATCH_SETTING, 120f, 60f, new float[] {60f, 120f}, 0f);
        String message = RefreshDropPrompt.message(context, settled, 35, "vivo", "iQOO").toString();
        assertTrue("the diagnosis's own sentence",
                message.contains(context.getString(R.string.refresh_diag_needs_match_setting, "120", "60", "60, 120")));
        assertTrue("the OEM unlock steps", message.contains("OriginOS"));
    }

    private static RefreshSwitchDiagnosis.Result result(float voteHz, float activeHz) {
        return new RefreshSwitchDiagnosis.Result(RefreshSwitchDiagnosis.Cause.UNEXPLAINED, voteHz, activeHz,
                new float[] {activeHz, voteHz}, 0f);
    }

    private static RefreshSwitchDiagnosis.Result screenOfOnly(float voteHz, float activeHz) {
        return new RefreshSwitchDiagnosis.Result(RefreshSwitchDiagnosis.Cause.NO_MODE, voteHz, activeHz,
                new float[] {activeHz}, 0f);
    }

    private static RefreshSwitchDiagnosis.Result because(RefreshSwitchDiagnosis.Cause cause, float voteHz,
                                                         float activeHz) {
        return new RefreshSwitchDiagnosis.Result(cause, voteHz, activeHz, new float[] {activeHz, voteHz}, 0f);
    }

    private static Display.Mode mode(int id, float hz, float... alternatives) {
        return RefreshSwitchMonitorTest.mode(id, hz, alternatives);
    }
}
