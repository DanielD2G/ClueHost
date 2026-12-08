package com.limelight.ui;

import android.content.Context;
import android.content.res.Resources;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.util.AttributeSet;
import android.view.View;

import androidx.core.content.res.ResourcesCompat;

import com.limelight.R;

import java.util.Locale;

/**
 * Circular arc rating ring gauge for IGDB Members and Critics scores (0-100).
 * Draws a crisp 360-degree track, a score-colored rounded-cap progress arc, a bold numeric center score,
 * and caption + formatted review count below. Adapts cleanly to Night, OLED, Day, and High Contrast themes.
 */
public class IgdbRatingRingView extends View {
    private final Paint trackPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint arcPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint scorePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint labelPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint countPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF arcBounds = new RectF();

    private final float density;
    private final float ringDiameter;
    private final float strokeWidth;
    private final boolean day;
    private final boolean highContrast;

    private int score = -1;
    private CharSequence label = "";
    private String countText = "";

    public IgdbRatingRingView(Context context) {
        this(context, null);
    }

    public IgdbRatingRingView(Context context, AttributeSet attrs) {
        super(context, attrs);
        Resources res = context.getResources();
        density = res.getDisplayMetrics().density;
        float scaled = res.getDisplayMetrics().scaledDensity;
        AppTheme.Look look = AppTheme.look(context);
        day = look == AppTheme.Look.DAY;
        highContrast = look == AppTheme.Look.HIGH_CONTRAST;

        ringDiameter = 68f * density;
        strokeWidth = 6f * density;

        trackPaint.setStyle(Paint.Style.STROKE);
        trackPaint.setStrokeWidth(strokeWidth);
        trackPaint.setColor(highContrast ? 0x4DFFFFFF : ResourcesCompat.getColor(res,
                day ? R.color.nj_day_rating_ring_track : R.color.nj_rating_ring_track, null));

        arcPaint.setStyle(Paint.Style.STROKE);
        arcPaint.setStrokeWidth(strokeWidth);
        arcPaint.setStrokeCap(Paint.Cap.ROUND);

        Typeface bold = loadBoldFace(context);
        scorePaint.setTextAlign(Paint.Align.CENTER);
        scorePaint.setTextSize(21f * scaled);
        scorePaint.setTypeface(bold);
        scorePaint.setColor(ResourcesCompat.getColor(res,
                highContrast ? R.color.nj_hc_color_label
                        : day ? R.color.nj_day_color_label : R.color.nj_color_label, null));

        labelPaint.setTextAlign(Paint.Align.CENTER);
        labelPaint.setTextSize(13f * scaled);
        labelPaint.setTypeface(bold);
        labelPaint.setColor(ResourcesCompat.getColor(res,
                highContrast ? R.color.nj_hc_color_label
                        : day ? R.color.nj_day_color_label : R.color.nj_color_label, null));

        countPaint.setTextAlign(Paint.Align.CENTER);
        countPaint.setTextSize(12f * scaled);
        countPaint.setColor(ResourcesCompat.getColor(res,
                highContrast ? R.color.nj_hc_color_label_secondary
                        : day ? R.color.nj_day_color_label_secondary : R.color.nj_color_label_secondary, null));
    }

    private static Typeface loadBoldFace(Context context) {
        try {
            Typeface tf = ResourcesCompat.getFont(context, R.font.figtree_700);
            if (tf != null) return tf;
        } catch (RuntimeException ignored) {
            // Fall back to system bold typeface.
        }
        return Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD);
    }

    /** Binds an IGDB score (0..100), optional review count, and caption label (e.g. Members or Critics). */
    public void setRating(double rawScore, Integer count, CharSequence caption) {
        int clamped = Math.max(0, Math.min(100, (int) Math.round(rawScore)));
        this.score = clamped;
        this.label = caption == null ? "" : caption;
        this.countText = count != null && count > 0 ? formatCount(count) : "";
        arcPaint.setColor(arcColorFor(clamped));
        StringBuilder desc = new StringBuilder();
        if (this.label.length() > 0) desc.append(this.label).append(": ");
        desc.append(clamped).append(" / 100");
        if (!this.countText.isEmpty()) desc.append(" (").append(this.countText).append(")");
        setContentDescription(desc.toString());
        invalidate();
    }

    /** Compact count formatting (e.g. 394120 -> "394k", 1420 -> "1.4k", 128 -> "128"). */
    public static String formatCount(int count) {
        if (count >= 100_000) {
            return String.format(Locale.US, "%dk", Math.round(count / 1000.0));
        }
        if (count >= 1_000) {
            double k = count / 1000.0;
            return k >= 10.0 ? String.format(Locale.US, "%dk", Math.round(k))
                    : String.format(Locale.US, "%.1fk", k);
        }
        return String.valueOf(count);
    }

    private int arcColorFor(int value) {
        if (highContrast) return 0xFFFFFFFF;
        Resources res = getResources();
        if (value >= 75) {
            return ResourcesCompat.getColor(res, day ? R.color.nj_day_rating_good : R.color.nj_rating_good, null);
        }
        if (value >= 50) {
            return ResourcesCompat.getColor(res, day ? R.color.nj_day_rating_mid : R.color.nj_rating_mid, null);
        }
        return ResourcesCompat.getColor(res, day ? R.color.nj_day_rating_low : R.color.nj_rating_low, null);
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        int desiredW = Math.round(ringDiameter + 40f * density);
        float textH = (labelPaint.descent() - labelPaint.ascent())
                + (countPaint.descent() - countPaint.ascent()) + 20f * density;
        int desiredH = Math.round(ringDiameter + textH + 8f * density);
        setMeasuredDimension(resolveSize(desiredW, widthMeasureSpec), resolveSize(desiredH, heightMeasureSpec));
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        if (score < 0) return;
        float cx = getWidth() / 2f;
        float top = 4f * density;
        float half = ringDiameter / 2f;
        float inset = strokeWidth / 2f;
        arcBounds.set(cx - half + inset, top + inset, cx + half - inset, top + ringDiameter - inset);

        canvas.drawOval(arcBounds, trackPaint);
        float sweep = 360f * (score / 100f);
        if (sweep > 0f) {
            canvas.drawArc(arcBounds, -90f, sweep, false, arcPaint);
        }

        float cy = top + half;
        float baseline = cy - (scorePaint.ascent() + scorePaint.descent()) / 2f;
        canvas.drawText(String.valueOf(score), cx, baseline, scorePaint);

        float labelY = top + ringDiameter + 14f * density - labelPaint.ascent();
        if (label.length() > 0) {
            canvas.drawText(label, 0, label.length(), cx, labelY, labelPaint);
        }
        if (!countText.isEmpty()) {
            float countY = labelY + (labelPaint.descent() - countPaint.ascent()) + 2f * density;
            canvas.drawText(countText, cx, countY, countPaint);
        }
    }
}
