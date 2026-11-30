package com.limelight.binding.video;

import android.content.Context;

/**
 * When a screen held below the stream's refresh vote deserves the Stream Doctor's prompt. It fires from the settled
 * {@link RefreshSwitchDiagnosis.Result} the overlay's status line and the doctor's display-pacing evidence already use,
 * so the prompt says exactly what the diagnosis found and never appears while the screen follows the vote. A run of a
 * held screen prompts once, so a panel that falls back every few seconds is not announced each time; a new stream arms
 * it again.
 */
public final class RefreshDropPrompt {
    private boolean fired;

    /** A new stream, or a new vote: a later drop may prompt again. */
    public void reset() {
        fired = false;
    }

    /**
     * Whether to prompt now for {@code settled}, the monitor's settled diagnosis. Nothing to follow, a screen that
     * holds, and a screen at or above the vote are not drops; neither is the same drop again after it prompted once.
     */
    public boolean fires(RefreshSwitchDiagnosis.Result settled) {
        if (fired || settled == null || !settled.mismatch() || !Float.isFinite(settled.voteHz)
                || !Float.isFinite(settled.activeHz) || settled.activeHz <= 0f
                || settled.activeHz >= settled.voteHz - 0.5f) {
            return false;
        }
        fired = true;
        return true;
    }

    /** The prompt for a diagnosed drop: the diagnosis's own sentence, and the OEM steps when they apply. */
    public static CharSequence message(Context context, RefreshSwitchDiagnosis.Result settled, int sdk,
                                       String manufacturer, String brand) {
        StringBuilder message = new StringBuilder(RefreshSwitchDiagnosis.describe(context, settled));
        String hint = oemHint(settled, sdk, manufacturer, brand);
        return hint == null ? message : message.append("\n\n").append(hint);
    }

    /** The OEM steps to unlock a high-refresh screen held near 60 Hz, or null when no OEM steps apply. */
    public static String oemHint(RefreshSwitchDiagnosis.Result settled, int sdk, String manufacturer, String brand) {
        if (settled == null || !offersHighRefresh(settled)) return null;
        // Battery saver and heat name their own limit; an OEM app setting is not what holds the screen there.
        if (settled.cause == RefreshSwitchDiagnosis.Cause.BATTERY_SAVER
                || settled.cause == RefreshSwitchDiagnosis.Cause.THERMAL) {
            return null;
        }
        // The doctor's own clamp check, from the same result and with the stream's own vote.
        Android15ArrCompat.DisplayPacingSignal signal = Android15ArrCompat.buildSignal(sdk, manufacturer, brand,
                false, false, settled.voteHz, settled.activeHz, settled.voteHz, 0, settled);
        return signal.hasWarning() ? signal.oemUnlockHint : null;
    }

    // A screen that has no rate above 60 Hz has no high-refresh mode for an OEM setting to unlock.
    private static boolean offersHighRefresh(RefreshSwitchDiagnosis.Result settled) {
        for (float rate : settled.rates) {
            if (rate > Android15ArrCompat.SIXTY_HZ_CLAMP_CEILING) return true;
        }
        return false;
    }
}
