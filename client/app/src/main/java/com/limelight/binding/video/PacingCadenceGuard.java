package com.limelight.binding.video;

import java.util.Locale;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * Coordinates zero-debt reconnect/cadence-shift flushing (Nightjar #7), bounded residency in
 * Smoothest and mismatched-refresh modes (Nightjar #7, #197), and device-validated Codec2
 * display-queue watching without growing {@link MediaCodecDecoderRenderer}.
 */
public final class PacingCadenceGuard {
    /** Consecutive frames exceeding the mismatched-refresh residency budget before trimming one frame. */
    public static final int SUSTAINED_RESIDENCY_FRAMES = 8;
    /** Minimum live {@code OnFrameRenderedListener} callbacks required before trusting C2 display-queue depth. */
    public static final int VALIDATED_CALLBACK_MIN = 3;
    /** Maximum residency multiplier allowed on a matched refresh in Smoothest before warning/trim. */
    static final long MATCHED_RESIDENCY_NUMERATOR = 2;
    /** Relative cadence change threshold (1.5%) that marks a stream or display cadence shift. */
    static final double CADENCE_SHIFT_TOLERANCE = 0.015;
    /** Relative error threshold (1.5%) for considering display refresh an integer multiple/divisor of stream FPS. */
    static final double INTEGER_MULTIPLE_TOLERANCE = 0.015;

    public enum Action {
        /** Residency is within budget; present normally. */
        HOLD,
        /** Drop one stale decoded frame to bleed sustained queue debt on a mismatched refresh. */
        TRIM_ONE_FRAME,
        /** A reconnect or cadence shift occurred; clear debt/residency accumulators before presenting. */
        FLUSH_STALE_CADENCE
    }

    private final AtomicBoolean pendingFlush = new AtomicBoolean(false);
    private final AtomicInteger observedRenderCallbacks = new AtomicInteger(0);
    private int lastStreamMilliHz;
    private long lastDisplayRefreshNs;
    private int consecutiveOverBudget;
    private int totalTrims;
    private long peakResidencyNs;
    private boolean lastMismatchedRefresh;

    /**
     * Marks that the stream reconnected or resumed and any pre-reconnect decoder/display queue
     * debt or presentation timestamps must be flushed before presenting new frames (Nightjar #7).
     */
    public synchronized void onReconnect() {
        pendingFlush.set(true);
        consecutiveOverBudget = 0;
        peakResidencyNs = 0;
    }

    /**
     * Records a new stream setup or dynamic stream/display rate change. Triggers a pending
     * zero-debt flush when the stream or panel cadence shifted meaningfully.
     */
    public synchronized boolean onStreamOrDisplayCadence(int streamFrameRateMilliHz, long displayRefreshNs) {
        boolean shifted = isSignificantCadenceShift(lastStreamMilliHz, streamFrameRateMilliHz)
                || isSignificantIntervalShift(lastDisplayRefreshNs, displayRefreshNs);
        if (lastStreamMilliHz == 0 || shifted) {
            pendingFlush.set(true);
            consecutiveOverBudget = 0;
            peakResidencyNs = 0;
        }
        if (streamFrameRateMilliHz > 0) {
            lastStreamMilliHz = streamFrameRateMilliHz;
        }
        if (displayRefreshNs > 0) {
            lastDisplayRefreshNs = displayRefreshNs;
        }
        lastMismatchedRefresh = isMismatchedRefresh(lastStreamMilliHz, lastDisplayRefreshNs);
        return shifted;
    }

    /** Consumes the one-shot pending zero-debt flush flag. */
    public boolean consumePendingFlush() {
        return pendingFlush.getAndSet(false);
    }

    /** Resets transient residency state after a MediaCodec flush, restart, or reset. */
    public synchronized void onFlushOrReset() {
        pendingFlush.set(false);
        consecutiveOverBudget = 0;
        peakResidencyNs = 0;
    }

    /** Records a live {@code MediaCodec.OnFrameRenderedListener} callback from the display compositor. */
    public void onFrameRenderedCallback() {
        observedRenderCallbacks.updateAndGet(v -> v < VALIDATED_CALLBACK_MIN ? v + 1 : v);
    }

    /** Whether live render callbacks have been observed on this session so C2 queue timings are trustworthy. */
    public boolean hasValidatedDisplayCallbacks() {
        return observedRenderCallbacks.get() >= VALIDATED_CALLBACK_MIN;
    }

    /**
     * Whether {@link DecoderQueuePolicy.Debt} may watch the display queue on {@code decoderName}.
     * Always enabled for Shield/Tegra decoders (Nightjar #7); enabled for Codec2 decoders only
     * when live {@code OnFrameRenderedListener} callbacks have been verified on this device.
     */
    public static boolean watchesDisplayQueue(String decoderName, boolean validatedC2Callbacks) {
        if (decoderName == null) {
            return false;
        }
        if (DecoderQueuePolicy.watchesDisplayQueue(decoderName)) {
            return true;
        }
        String lower = decoderName.toLowerCase(Locale.ROOT);
        return validatedC2Callbacks && lower.startsWith("c2.") && !lower.startsWith("c2.android.");
    }

    /**
     * Whether the display refresh period is NOT a clean integer multiple or divisor of the stream
     * frame rate (e.g. 60 fps on 90/144 Hz, or dynamic MIUI/LTPO refresh shifts).
     */
    public static boolean isMismatchedRefresh(int streamFrameRateMilliHz, long displayRefreshNs) {
        if (streamFrameRateMilliHz <= 0 || displayRefreshNs <= 0) {
            return false;
        }
        double streamHz = streamFrameRateMilliHz / 1000.0;
        double displayHz = 1_000_000_000.0 / displayRefreshNs;
        if (streamHz <= 0.0 || displayHz <= 0.0) {
            return false;
        }
        double ratio = displayHz >= streamHz ? (displayHz / streamHz) : (streamHz / displayHz);
        double nearest = Math.max(1.0, Math.rint(ratio));
        double relError = Math.abs(ratio - nearest) / nearest;
        return relError > INTEGER_MULTIPLE_TOLERANCE;
    }

    /**
     * Computes the maximum allowed decoder residency before sustained queue debt should be trimmed.
     * Mismatched refresh rates tighten the cap to 1.5 frame intervals so Smoothest never accumulates
     * multi-frame latency drift while still absorbing one cadence beat.
     */
    public static long residencyBudgetNs(long frameIntervalNs, long displayRefreshNs, boolean mismatchedRefresh) {
        if (frameIntervalNs <= 0) {
            return 0;
        }
        if (!mismatchedRefresh) {
            return frameIntervalNs * MATCHED_RESIDENCY_NUMERATOR;
        }
        long oneAndHalf = frameIntervalNs + (frameIntervalNs / 2);
        long withHalfRefresh = displayRefreshNs > 0 ? frameIntervalNs + (displayRefreshNs / 2) : oneAndHalf;
        return Math.min(oneAndHalf, Math.max(frameIntervalNs, withHalfRefresh));
    }

    /**
     * Evaluates one decoded frame's residency in Smoothest or Cap-FPS pacing. Requires
     * {@link #SUSTAINED_RESIDENCY_FRAMES} consecutive over-budget frames before requesting a
     * single-frame trim, preventing jitter-induced drops while bounding persistent latency growth.
     */
    public synchronized Action evaluateResidency(long inputToOutputNs, long frameIntervalNs,
                                                 long displayRefreshNs, int framesBehind,
                                                 boolean smoothestMode) {
        if (pendingFlush.getAndSet(false)) {
            consecutiveOverBudget = 0;
            return Action.FLUSH_STALE_CADENCE;
        }
        if (!smoothestMode || inputToOutputNs <= 0 || frameIntervalNs <= 0) {
            consecutiveOverBudget = 0;
            return Action.HOLD;
        }
        if (inputToOutputNs > peakResidencyNs) {
            peakResidencyNs = inputToOutputNs;
        }
        boolean mismatched = lastStreamMilliHz > 0
                ? isMismatchedRefresh(lastStreamMilliHz, displayRefreshNs)
                : isMismatchedRefresh((int) Math.round(1_000_000_000_000.0 / frameIntervalNs), displayRefreshNs);
        lastMismatchedRefresh = mismatched;
        long budgetNs = residencyBudgetNs(frameIntervalNs, displayRefreshNs, mismatched);
        boolean overBudget = inputToOutputNs > budgetNs && (framesBehind >= 1 || inputToOutputNs > budgetNs + frameIntervalNs / 2);
        if (overBudget) {
            consecutiveOverBudget++;
            if (consecutiveOverBudget >= SUSTAINED_RESIDENCY_FRAMES) {
                consecutiveOverBudget = 0;
                totalTrims++;
                return Action.TRIM_ONE_FRAME;
            }
        } else {
            consecutiveOverBudget = 0;
        }
        return Action.HOLD;
    }

    /** Resets debt, residency, and display-queue state on a zero-debt flush. */
    static void resetAccumulators(DecoderQueuePolicy.Debt debt, DecoderQueuePolicy.Residency residency,
                                  DisplayQueueWatch displayQueue) {
        if (debt != null) {
            debt.reset();
        }
        if (residency != null) {
            residency.reset();
        }
        if (displayQueue != null) {
            displayQueue.configure(false, 0);
        }
    }

    public synchronized int totalTrims() {
        return totalTrims;
    }

    public synchronized long peakResidencyNs() {
        return peakResidencyNs;
    }

    public synchronized boolean isLastMismatchedRefresh() {
        return lastMismatchedRefresh;
    }

    private static boolean isSignificantCadenceShift(int oldMilliHz, int newMilliHz) {
        if (oldMilliHz <= 0 || newMilliHz <= 0) {
            return false;
        }
        return Math.abs(newMilliHz - oldMilliHz) > oldMilliHz * CADENCE_SHIFT_TOLERANCE;
    }

    private static boolean isSignificantIntervalShift(long oldNs, long newNs) {
        if (oldNs <= 0 || newNs <= 0) {
            return false;
        }
        return Math.abs(newNs - oldNs) > oldNs * CADENCE_SHIFT_TOLERANCE;
    }
}
