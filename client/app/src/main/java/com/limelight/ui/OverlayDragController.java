/**
 * Free-drag touch controller for Nightjar's Performance HUD with edge/center magnetic snapping
 * and normalized coordinate persistence across rotations and foldable screen changes.
 *
 * <p>Inspired by Moonlight V+'s draggable performance overlay (qiin2333/moonlight-vplus, GPL-3.0).
 */
package com.limelight.ui;

import android.graphics.Rect;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.widget.FrameLayout;

import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;

/** Handles dragging a stream HUD overlay inside the parent's cutout-safe area. */
public final class OverlayDragController {
    /** Receives drag commit callbacks with normalized {@code [0, 1]} coordinates. */
    public interface Callback {
        boolean allowVerticalScrollFirst();
        void onDragCommitted(float normX, float normY);
        boolean onUntrackedTouch(View view, MotionEvent event);
    }

    private static final float SNAP_THRESHOLD_DP = 16f;

    private final View overlay;
    private final ViewGroup parent;
    private final OverlaySnapGuideView guideView;
    private final Callback callback;
    private final float touchSlop;
    private final float snapThresholdPx;
    private final int marginPx;

    private boolean tracking;
    private boolean dragging;
    private float downRawX;
    private float downRawY;
    private float startViewX;
    private float startViewY;
    private float lastNormX;
    private float lastNormY;

    public OverlayDragController(View overlay, ViewGroup parent,
                                 OverlaySnapGuideView guideView, Callback callback) {
        this.overlay = overlay;
        this.parent = parent;
        this.guideView = guideView;
        this.callback = callback;
        float density = overlay.getResources().getDisplayMetrics().density;
        this.touchSlop = ViewConfiguration.get(overlay.getContext()).getScaledTouchSlop();
        this.snapThresholdPx = SNAP_THRESHOLD_DP * density;
        this.marginPx = Math.round(10f * density);
    }

    /** Handles touch events on the overlay; returns true when consumed by dragging. */
    public boolean onTouch(View v, MotionEvent event) {
        if (parent == null || parent.getWidth() <= 0 || overlay.getWidth() <= 0) {
            return callback != null && callback.onUntrackedTouch(v, event);
        }
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                tracking = true;
                dragging = false;
                downRawX = event.getRawX();
                downRawY = event.getRawY();
                startViewX = overlay.getLeft();
                startViewY = overlay.getTop();
                return !(callback != null && callback.allowVerticalScrollFirst());
            case MotionEvent.ACTION_MOVE: {
                if (!tracking) {
                    return false;
                }
                float dx = event.getRawX() - downRawX;
                float dy = event.getRawY() - downRawY;
                if (!dragging) {
                    boolean verticalScrollFirst = callback != null && callback.allowVerticalScrollFirst();
                    if (verticalScrollFirst) {
                        // In scrollable Debug mode, only engage drag on deliberate horizontal pull
                        // so vertical scrolling remains natural.
                        if (Math.abs(dx) > touchSlop * 1.5f && Math.abs(dx) > Math.abs(dy) * 1.25f) {
                            dragging = true;
                            overlay.getParent().requestDisallowInterceptTouchEvent(true);
                        } else {
                            return false;
                        }
                    } else if (Math.hypot(dx, dy) > touchSlop) {
                        dragging = true;
                    } else {
                        return true;
                    }
                }
                Rect safe = computeSafeArea(parent, marginPx);
                OverlayDragMath.SnapResult snapped = OverlayDragMath.snap(
                        startViewX + dx, startViewY + dy, safe,
                        overlay.getWidth(), overlay.getHeight(), snapThresholdPx);
                applyAbsolutePosition(overlay, parent, snapped.x, snapped.y);
                lastNormX = snapped.normX;
                lastNormY = snapped.normY;
                if (guideView != null) {
                    guideView.showGuides(safe, snapped.guideX, snapped.guideY);
                }
                return true;
            }
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_CANCEL: {
                boolean wasDragging = dragging;
                tracking = false;
                dragging = false;
                if (guideView != null) {
                    guideView.hideGuides();
                }
                if (wasDragging) {
                    if (callback != null) {
                        callback.onDragCommitted(lastNormX, lastNormY);
                    }
                    return true;
                }
                return callback != null && callback.onUntrackedTouch(v, event);
            }
            default:
                return dragging;
        }
    }

    /** Places {@code overlay} from persisted normalized coordinates inside the cutout-safe area. */
    public static boolean applyNormalizedPosition(View overlay, ViewGroup parent,
                                                  float normX, float normY, int marginPx) {
        if (overlay == null || parent == null || overlay.getVisibility() != View.VISIBLE
                || parent.getWidth() <= 0 || overlay.getWidth() <= 0) {
            return false;
        }
        Rect safe = computeSafeArea(parent, marginPx);
        int[] px = OverlayDragMath.toPixels(normX, normY, safe, overlay.getWidth(), overlay.getHeight());
        applyAbsolutePosition(overlay, parent, px[0], px[1]);
        return true;
    }

    /** Computes the cutout-safe area inside {@code parent}. */
    public static Rect computeSafeArea(View parent, int marginPx) {
        WindowInsetsCompat insets = ViewCompat.getRootWindowInsets(parent);
        Insets cutout = insets == null ? Insets.NONE : insets.getInsets(WindowInsetsCompat.Type.displayCutout());
        return OverlayPlacement.safeArea(parent, cutout, marginPx);
    }

    private static void applyAbsolutePosition(View overlay, ViewGroup parent, int x, int y) {
        if (!(overlay.getLayoutParams() instanceof FrameLayout.LayoutParams)) {
            return;
        }
        FrameLayout.LayoutParams params = (FrameLayout.LayoutParams) overlay.getLayoutParams();
        int leftMargin = Math.max(0, x - parent.getPaddingLeft());
        int topMargin = Math.max(0, y - parent.getPaddingTop());
        int gravity = Gravity.TOP | Gravity.LEFT;
        if (params.gravity != gravity || params.leftMargin != leftMargin || params.topMargin != topMargin
                || params.rightMargin != 0 || params.bottomMargin != 0) {
            params.gravity = gravity;
            params.leftMargin = leftMargin;
            params.topMargin = topMargin;
            params.rightMargin = 0;
            params.bottomMargin = 0;
            params.setMarginStart(leftMargin);
            params.setMarginEnd(0);
            overlay.setLayoutParams(params);
        }
    }
}
