package com.limelight.ui;

import android.app.Activity;
import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.Resources;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.graphics.drawable.StateListDrawable;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import androidx.activity.ComponentActivity;
import androidx.activity.OnBackPressedCallback;
import androidx.annotation.DrawableRes;
import androidx.core.content.res.ResourcesCompat;

import com.google.android.material.button.MaterialButton;
import com.limelight.R;

import java.util.List;
import java.util.function.Consumer;

/**
 * Crisp inverted dropdown popover for Library platform and sort selection.
 *
 * <p>Uses inverted pure-white contrast ({@code #FFFFFF} surface with {@code #0B0D12} ink) in Night and OLED themes,
 * inverted dark obsidian ({@code #111318} surface with {@code #F5F7FA} ink) in Day mode, and AAA monochrome in
 * High Contrast. Mounts as an anchored in-window floating card inside the activity content root so touch outside,
 * D-pad traversal, Back dismissal, and spring entrance work consistently without separate window-token issues.
 */
public final class GlassFilterPopover {
    /** One selectable option row inside the popover. */
    public static final class Option {
        public final String key;
        public final CharSequence label;
        public final String badge;
        @DrawableRes public final int iconRes;
        public final boolean selected;

        public Option(String key, CharSequence label, String badge, @DrawableRes int iconRes, boolean selected) {
            this.key = key;
            this.label = label;
            this.badge = badge;
            this.iconRes = iconRes;
            this.selected = selected;
        }
    }

    private final Activity activity;
    private final FrameLayout root;
    private final FrameLayout overlay;
    private final Runnable onDismiss;
    private OnBackPressedCallback backCallback;
    private boolean dismissed;

    private GlassFilterPopover(Activity activity, FrameLayout root, FrameLayout overlay, Runnable onDismiss) {
        this.activity = activity;
        this.root = root;
        this.overlay = overlay;
        this.onDismiss = onDismiss;
    }

    /** Styles a dropdown trigger button as a crisp inverted pill matching this popover's contrast system. */
    public static void styleTrigger(MaterialButton button, boolean primaryInverted) {
        Context context = button.getContext();
        Resources res = context.getResources();
        AppTheme.Look look = AppTheme.look(context);
        boolean hc = look == AppTheme.Look.HIGH_CONTRAST;
        boolean day = look == AppTheme.Look.DAY;
        float density = res.getDisplayMetrics().density;

        int fill;
        int ink;
        int strokeColor;
        int strokeWidth;
        if (primaryInverted) {
            fill = ResourcesCompat.getColor(res, hc ? R.color.nj_hc_popover_fill
                    : day ? R.color.nj_day_popover_fill : R.color.nj_popover_fill, null);
            ink = ResourcesCompat.getColor(res, hc ? R.color.nj_hc_popover_ink
                    : day ? R.color.nj_day_popover_ink : R.color.nj_popover_ink, null);
            strokeColor = hc ? ink : (day ? 0x26FFFFFF : 0x1A0F172A);
            strokeWidth = Math.max(1, Math.round(density * (hc ? 2f : 0.75f)));
        } else {
            fill = ResourcesCompat.getColor(res, hc ? R.color.nj_glass_chrome_solid_fill
                    : day ? R.color.nj_day_glass_chrome_baked_fill : R.color.nj_glass_chrome_baked_fill, null);
            ink = ResourcesCompat.getColor(res, hc ? R.color.nj_hc_color_label
                    : day ? R.color.nj_day_color_label : R.color.nj_color_label, null);
            strokeColor = ResourcesCompat.getColor(res, hc ? R.color.nj_hc_color_rim
                    : day ? R.color.nj_day_glass_chrome_live_hairline : R.color.nj_glass_chrome_live_rim_top, null);
            strokeWidth = Math.max(1, Math.round(density * (hc ? 2f : 1f)));
        }

        GradientDrawable shape = new GradientDrawable();
        shape.setCornerRadius(res.getDimension(R.dimen.nj_radius_capsule));
        shape.setColor(fill);
        shape.setStroke(strokeWidth, strokeColor);
        button.setBackgroundTintList(null);
        button.setBackground(shape);
        button.setTextColor(ink);
        button.setIconTint(ColorStateList.valueOf(ink));
    }

    /** Shows the inverted popover anchored below {@code anchor}. */
    public static GlassFilterPopover show(Activity activity, View anchor, List<Option> options,
            Consumer<Option> onChoose, Runnable onDismiss) {
        FrameLayout root = activity.findViewById(android.R.id.content);
        Resources res = activity.getResources();
        float density = res.getDisplayMetrics().density;
        AppTheme.Look look = AppTheme.look(activity);
        boolean hc = look == AppTheme.Look.HIGH_CONTRAST;
        boolean day = look == AppTheme.Look.DAY;

        int bgColor = ResourcesCompat.getColor(res, hc ? R.color.nj_hc_popover_fill
                : day ? R.color.nj_day_popover_fill : R.color.nj_popover_fill, null);
        int ink = ResourcesCompat.getColor(res, hc ? R.color.nj_hc_popover_ink
                : day ? R.color.nj_day_popover_ink : R.color.nj_popover_ink, null);
        int inkSecondary = ResourcesCompat.getColor(res, hc ? R.color.nj_hc_popover_ink_secondary
                : day ? R.color.nj_day_popover_ink_secondary : R.color.nj_popover_ink_secondary, null);
        int selectedFill = ResourcesCompat.getColor(res, hc ? R.color.nj_hc_popover_selected_fill
                : day ? R.color.nj_day_popover_selected_fill : R.color.nj_popover_selected_fill, null);
        int separatorColor = ResourcesCompat.getColor(res, day ? R.color.nj_day_popover_separator
                : R.color.nj_popover_separator, null);

        FrameLayout overlay = new FrameLayout(activity);
        overlay.setId(R.id.glass_filter_popover_overlay);
        overlay.setClickable(true);
        overlay.setFocusable(false);
        overlay.setBackgroundColor(day ? 0x260F172A : 0x59000000);

        GlassFilterPopover popover = new GlassFilterPopover(activity, root, overlay, onDismiss);
        overlay.setOnClickListener(v -> popover.dismiss());
        overlay.setOnKeyListener((v, keyCode, event) -> {
            if (keyCode == KeyEvent.KEYCODE_BACK && event.getAction() == KeyEvent.ACTION_UP) {
                popover.dismiss();
                return true;
            }
            return false;
        });

        LinearLayout card = new LinearLayout(activity);
        card.setId(R.id.glass_filter_popover_card);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setElevation(18f * density);
        int padV = Math.round(6f * density);
        card.setPadding(0, padV, 0, padV);

        GradientDrawable cardBg = new GradientDrawable();
        cardBg.setCornerRadius(16f * density);
        cardBg.setColor(bgColor);
        cardBg.setStroke(Math.max(1, Math.round(density * (hc ? 2f : 1f))), hc ? ink : separatorColor);
        card.setBackground(cardBg);
        card.setClipToOutline(true);

        ScrollView scroll = new ScrollView(activity);
        scroll.setVerticalScrollBarEnabled(false);
        scroll.setOverScrollMode(View.OVER_SCROLL_NEVER);
        LinearLayout list = new LinearLayout(activity);
        list.setOrientation(LinearLayout.VERTICAL);
        scroll.addView(list, new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        card.addView(scroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        View firstFocus = null;
        int rowHeight = Math.round(48f * density);
        int rowPadH = Math.round(14f * density);
        int rowMarginH = Math.round(6f * density);

        for (int i = 0; i < options.size(); i++) {
            Option option = options.get(i);
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setMinimumHeight(rowHeight);
            row.setPadding(rowPadH, Math.round(10f * density), rowPadH, Math.round(10f * density));
            row.setClickable(true);
            row.setFocusable(true);
            row.setTag(option.key);
            row.setSelected(option.selected);
            row.setBackground(rowBackground(density, option.selected ? selectedFill : Color.TRANSPARENT, selectedFill));

            if (option.iconRes != 0) {
                ImageView icon = new ImageView(activity);
                icon.setImageResource(option.iconRes);
                icon.setImageTintList(ColorStateList.valueOf(ink));
                icon.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
                LinearLayout.LayoutParams iconLp = new LinearLayout.LayoutParams(
                        Math.round(18f * density), Math.round(18f * density));
                iconLp.setMarginEnd(Math.round(10f * density));
                row.addView(icon, iconLp);
            }

            TextView label = new TextView(activity);
            label.setText(option.label);
            label.setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f);
            label.setTextColor(ink);
            label.setSingleLine(true);
            label.setEllipsize(android.text.TextUtils.TruncateAt.END);
            label.setTypeface(label.getTypeface(), option.selected ? android.graphics.Typeface.BOLD : android.graphics.Typeface.NORMAL);
            LinearLayout.LayoutParams labelLp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            row.addView(label, labelLp);

            if (option.badge != null && !option.badge.isEmpty()) {
                TextView count = new TextView(activity);
                count.setText(option.badge);
                count.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f);
                count.setTextColor(inkSecondary);
                LinearLayout.LayoutParams countLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                countLp.setMarginStart(Math.round(8f * density));
                row.addView(count, countLp);
            }

            ImageView check = new ImageView(activity);
            check.setImageResource(R.drawable.ic_check);
            check.setImageTintList(ColorStateList.valueOf(ink));
            check.setVisibility(option.selected ? View.VISIBLE : View.INVISIBLE);
            check.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
            LinearLayout.LayoutParams checkLp = new LinearLayout.LayoutParams(
                    Math.round(18f * density), Math.round(18f * density));
            checkLp.setMarginStart(Math.round(10f * density));
            row.addView(check, checkLp);

            row.setOnClickListener(v -> {
                Haptics.feedback(v, Haptics.Event.CONFIRM);
                popover.dismiss();
                if (onChoose != null) onChoose.accept(option);
            });

            LinearLayout.LayoutParams rowLp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            rowLp.setMargins(rowMarginH, Math.round(1f * density), rowMarginH, Math.round(1f * density));
            list.addView(row, rowLp);

            if (option.selected || firstFocus == null) firstFocus = row;
        }

        int screenW = res.getDisplayMetrics().widthPixels;
        int screenH = res.getDisplayMetrics().heightPixels;
        int cardW = Math.min(Math.round(288f * density), Math.max(Math.round(220f * density), screenW - Math.round(32f * density)));
        int maxH = Math.round(screenH * 0.56f);

        int[] rootLoc = new int[2];
        int[] anchorLoc = new int[2];
        root.getLocationInWindow(rootLoc);
        if (anchor != null) anchor.getLocationInWindow(anchorLoc);
        int margin = Math.round(16f * density);
        int left = anchor == null ? margin : Math.max(margin, Math.min(anchorLoc[0] - rootLoc[0], screenW - cardW - margin));
        int top = anchor == null ? Math.round(96f * density)
                : Math.min(anchorLoc[1] - rootLoc[1] + anchor.getHeight() + Math.round(8f * density), screenH - Math.round(180f * density));

        FrameLayout.LayoutParams cardLp = new FrameLayout.LayoutParams(cardW, ViewGroup.LayoutParams.WRAP_CONTENT);
        cardLp.leftMargin = left;
        cardLp.topMargin = Math.max(margin, top);
        overlay.addView(card, cardLp);

        // Clamp tall lists cleanly within screen bounds.
        card.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> {
            if (b - t > maxH) {
                ViewGroup.LayoutParams lp = card.getLayoutParams();
                if (lp.height != maxH) {
                    lp.height = maxH;
                    card.setLayoutParams(lp);
                }
            }
        });

        root.addView(overlay, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        if (!Motion.reduced(activity)) {
            card.setTranslationY(-10f * density);
            card.setAlpha(0f);
            card.animate().alpha(1f).setDuration(120).start();
            Springs.translationY(card, 0f, Springs.Kind.SHEET);
        }

        if (activity instanceof ComponentActivity) {
            popover.backCallback = new OnBackPressedCallback(true) {
                @Override public void handleOnBackPressed() {
                    popover.dismiss();
                }
            };
            ((ComponentActivity) activity).getOnBackPressedDispatcher().addCallback(popover.backCallback);
        }
        if (firstFocus != null && !overlay.isInTouchMode()) {
            firstFocus.requestFocus();
        }
        return popover;
    }

    private static android.graphics.drawable.Drawable rowBackground(float density, int restFill, int pressedFill) {
        GradientDrawable normal = new GradientDrawable();
        normal.setCornerRadius(10f * density);
        normal.setColor(restFill);

        GradientDrawable focused = new GradientDrawable();
        focused.setCornerRadius(10f * density);
        focused.setColor(pressedFill);

        StateListDrawable states = new StateListDrawable();
        states.addState(new int[] {android.R.attr.state_focused}, focused);
        states.addState(new int[] {android.R.attr.state_hovered}, focused);
        states.addState(new int[] {}, normal);

        GradientDrawable mask = new GradientDrawable();
        mask.setCornerRadius(10f * density);
        mask.setColor(Color.WHITE);
        return new RippleDrawable(ColorStateList.valueOf(pressedFill), states, mask);
    }

    /** True while this popover overlay is attached and showing. */
    public boolean isShowing() {
        return !dismissed && overlay.getParent() != null;
    }

    /** Dismisses the popover cleanly and unregisters its Back handler. */
    public void dismiss() {
        if (dismissed) return;
        dismissed = true;
        if (backCallback != null) {
            backCallback.remove();
            backCallback = null;
        }
        root.removeView(overlay);
        if (onDismiss != null) onDismiss.run();
    }
}
