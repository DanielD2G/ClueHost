/**
 * Interactive 3-step display HDR calibration flow (minimum luminance / black floor, 10% window
 * peak luminance, and full-frame sustained luminance). Navigable by TV remote D-pad, gamepad,
 * keyboard, and touch; saves the measured luminance volume per display for Rubylight HDR streaming.
 */
package com.limelight;

import android.content.Context;
import android.content.pm.ActivityInfo;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.view.Display;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.SeekBar;
import android.widget.TextView;
import android.widget.Toast;

import androidx.appcompat.app.AppCompatActivity;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;

import com.limelight.preferences.StreamScreen;
import com.limelight.ui.DpadEchoFilter;
import com.limelight.ui.HdrCalibrationPatternView;
import com.limelight.utils.HdrCalibrationStore;
import com.limelight.utils.UiHelper;

public class HdrCalibrationActivity extends AppCompatActivity {
    private static final float STICK_THRESHOLD = 0.6f;
    private static final float STICK_RELEASE = 0.3f;
    private static final int COARSE_REPEAT_THRESHOLD = 6;

    private final DpadEchoFilter dpadEchoes = new DpadEchoFilter();

    private HdrCalibrationPatternView patternView;
    private View hudCard;
    private TextView stepBadge;
    private TextView displayBadge;
    private TextView stepTitle;
    private TextView sdrNotice;
    private TextView stepHint;
    private TextView valueReadout;
    private TextView pqReadout;
    private TextView summaryReadout;
    private SeekBar valueSlider;
    private Button btnCoarseDown;
    private Button btnFineDown;
    private Button btnFineUp;
    private Button btnCoarseUp;
    private Button btnBack;
    private Button btnReset;
    private Button btnClear;
    private Button btnNext;

    private String displayId = StreamScreen.BUILT_IN;
    private String displayLabel = "";
    private boolean hdrDisplaySupported;
    private boolean hasSavedCalibration;
    private boolean updatingSlider;
    private int currentStep = HdrCalibrationStore.STEP_MIN_LUMINANCE;
    private HdrCalibrationStore.Volume volume = HdrCalibrationStore.Volume.DEFAULT;
    private HdrCalibrationStore.PatternState pattern;
    private int lastStickAxisX;

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(UiHelper.localeContext(base));
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        UiHelper.setLocale(this);
        super.onCreate(savedInstanceState);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            WindowManager.LayoutParams lp = getWindow().getAttributes();
            lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            getWindow().setAttributes(lp);
        }
        hideSystemBars();

        setContentView(R.layout.hdr_calibration);

        patternView = findViewById(R.id.hdr_cal_pattern);
        hudCard = findViewById(R.id.hdr_cal_hud);
        stepBadge = findViewById(R.id.hdr_cal_step_badge);
        displayBadge = findViewById(R.id.hdr_cal_display_badge);
        stepTitle = findViewById(R.id.hdr_cal_step_title);
        sdrNotice = findViewById(R.id.hdr_cal_sdr_notice);
        stepHint = findViewById(R.id.hdr_cal_step_hint);
        valueReadout = findViewById(R.id.hdr_cal_value_readout);
        pqReadout = findViewById(R.id.hdr_cal_pq_readout);
        summaryReadout = findViewById(R.id.hdr_cal_summary_readout);
        valueSlider = findViewById(R.id.hdr_cal_slider);
        btnCoarseDown = findViewById(R.id.hdr_cal_coarse_down);
        btnFineDown = findViewById(R.id.hdr_cal_fine_down);
        btnFineUp = findViewById(R.id.hdr_cal_fine_up);
        btnCoarseUp = findViewById(R.id.hdr_cal_coarse_up);
        btnBack = findViewById(R.id.hdr_cal_back);
        btnReset = findViewById(R.id.hdr_cal_reset);
        btnClear = findViewById(R.id.hdr_cal_clear);
        btnNext = findViewById(R.id.hdr_cal_next);

        refreshDisplayContext(true);

        hudCard.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) ->
                patternView.setHudBottomInsetPx(Math.max(0, patternView.getHeight() - hudCard.getTop())));
        ViewCompat.setOnApplyWindowInsetsListener(hudCard, (view, windowInsets) -> {
            Insets bars = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
            int base = getResources().getDimensionPixelSize(R.dimen.space_m);
            view.setPadding(base + bars.left, base, base + bars.right, base + bars.bottom);
            return windowInsets;
        });

        valueSlider.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onProgressChanged(SeekBar seekBar, int progress, boolean fromUser) {
                if (!fromUser || updatingSlider || pattern == null) return;
                applyState(HdrCalibrationStore.setRaw(currentStep, volume, pattern.minRaw + progress));
            }

            @Override public void onStartTrackingTouch(SeekBar seekBar) {}
            @Override public void onStopTrackingTouch(SeekBar seekBar) {}
        });

        btnCoarseDown.setOnClickListener(v -> stepValue(-1, true));
        btnFineDown.setOnClickListener(v -> stepValue(-1, false));
        btnFineUp.setOnClickListener(v -> stepValue(1, false));
        btnCoarseUp.setOnClickListener(v -> stepValue(1, true));
        btnBack.setOnClickListener(v -> goBackOrCancel());
        btnReset.setOnClickListener(v -> resetCurrentStep());
        btnClear.setOnClickListener(v -> clearSavedCalibration());
        btnNext.setOnClickListener(v -> goNextOrSave());

        applyState(HdrCalibrationStore.pattern(currentStep, volume));
        valueSlider.requestFocus();
    }

    private void hideSystemBars() {
        getWindow().getDecorView().setSystemUiVisibility(
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                        | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                        | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_FULLSCREEN);
    }

    @Override
    public void onConfigurationChanged(Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        hideSystemBars();
        if (refreshDisplayContext(false)) {
            applyState(HdrCalibrationStore.pattern(currentStep, volume));
        }
    }

    /**
     * Refreshes the active display ID, label, and HDR capability (for example when a foldable
     * device folds or unfolds mid-calibration). Returns true if the active display identity
     * changed and saved calibration state was reloaded for the new panel.
     */
    private boolean refreshDisplayContext(boolean initialLoad) {
        StreamScreen screen = StreamScreen.of(this);
        String nextDisplayId = screen != null ? screen.id : StreamScreen.BUILT_IN;
        String nextDisplayLabel = screen != null ? screen.label(this) : getString(R.string.profiles_screen_built_in);
        boolean displayChanged = initialLoad || !nextDisplayId.equals(displayId);

        displayId = nextDisplayId;
        displayLabel = nextDisplayLabel;
        displayBadge.setText(displayLabel);

        hdrDisplaySupported = detectHdrDisplaySupport();
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            getWindow().setColorMode(hdrDisplaySupported
                    ? ActivityInfo.COLOR_MODE_HDR : ActivityInfo.COLOR_MODE_DEFAULT);
        }
        patternView.setHdrOutputEnabled(hdrDisplaySupported);
        sdrNotice.setVisibility(hdrDisplaySupported ? View.GONE : View.VISIBLE);

        if (displayChanged) {
            HdrCalibrationStore.Volume saved = HdrCalibrationStore.get(this, displayId);
            hasSavedCalibration = saved != null;
            volume = saved != null ? saved : HdrCalibrationStore.Volume.DEFAULT;
        }
        return displayChanged;
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) hideSystemBars();
        else dpadEchoes.reset();
    }

    @Override
    protected void onPause() {
        dpadEchoes.reset();
        super.onPause();
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (dpadEchoes.drop(event)) return true;
        return super.dispatchKeyEvent(event);
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        boolean coarseRepeat = event.getRepeatCount() >= COARSE_REPEAT_THRESHOLD || event.isShiftPressed();
        boolean buttonFocused = isActionButtonFocused();
        switch (keyCode) {
            case KeyEvent.KEYCODE_DPAD_LEFT:
                if (!buttonFocused) {
                    stepValue(-1, coarseRepeat);
                    return true;
                }
                return super.onKeyDown(keyCode, event);
            case KeyEvent.KEYCODE_DPAD_RIGHT:
                if (!buttonFocused) {
                    stepValue(1, coarseRepeat);
                    return true;
                }
                return super.onKeyDown(keyCode, event);
            case KeyEvent.KEYCODE_MINUS:
            case KeyEvent.KEYCODE_NUMPAD_SUBTRACT:
                stepValue(-1, coarseRepeat);
                return true;
            case KeyEvent.KEYCODE_PLUS:
            case KeyEvent.KEYCODE_EQUALS:
            case KeyEvent.KEYCODE_NUMPAD_ADD:
                stepValue(1, coarseRepeat);
                return true;
            case KeyEvent.KEYCODE_BUTTON_L1:
            case KeyEvent.KEYCODE_PAGE_DOWN:
                stepValue(-1, true);
                return true;
            case KeyEvent.KEYCODE_BUTTON_R1:
            case KeyEvent.KEYCODE_PAGE_UP:
                stepValue(1, true);
                return true;
            case KeyEvent.KEYCODE_DPAD_CENTER:
            case KeyEvent.KEYCODE_ENTER:
            case KeyEvent.KEYCODE_NUMPAD_ENTER:
            case KeyEvent.KEYCODE_BUTTON_A:
                if (!buttonFocused) {
                    goNextOrSave();
                    return true;
                }
                return super.onKeyDown(keyCode, event);
            case KeyEvent.KEYCODE_BACK:
            case KeyEvent.KEYCODE_ESCAPE:
            case KeyEvent.KEYCODE_BUTTON_B:
                goBackOrCancel();
                return true;
            case KeyEvent.KEYCODE_BUTTON_X:
            case KeyEvent.KEYCODE_R:
                resetCurrentStep();
                return true;
            default:
                return super.onKeyDown(keyCode, event);
        }
    }

    @Override
    public boolean onGenericMotionEvent(MotionEvent event) {
        if ((event.getSource() & InputDevice.SOURCE_JOYSTICK) != 0
                && event.getAction() == MotionEvent.ACTION_MOVE) {
            float axis = event.getAxisValue(MotionEvent.AXIS_X);
            if (Math.abs(axis) < STICK_RELEASE) {
                axis = event.getAxisValue(MotionEvent.AXIS_HAT_X);
            }
            int dir = axis >= STICK_THRESHOLD ? 1 : (axis <= -STICK_THRESHOLD ? -1 : 0);
            if (dir != 0 && dir != lastStickAxisX) {
                stepValue(dir, false);
                lastStickAxisX = dir;
                return true;
            }
            if (Math.abs(axis) < STICK_RELEASE) {
                lastStickAxisX = 0;
            }
        }
        return super.onGenericMotionEvent(event);
    }

    private boolean isActionButtonFocused() {
        View focused = getCurrentFocus();
        return focused == btnCoarseDown || focused == btnFineDown
                || focused == btnFineUp || focused == btnCoarseUp
                || focused == btnBack || focused == btnReset
                || focused == btnClear || focused == btnNext;
    }

    private boolean detectHdrDisplaySupport() {
        Display display = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R ? getDisplay() : null;
        if (display == null) {
            display = getWindowManager().getDefaultDisplay();
        }
        if (display == null) return false;
        Display.HdrCapabilities caps = display.getHdrCapabilities();
        if (caps == null) return false;
        int[] types = caps.getSupportedHdrTypes();
        return types != null && types.length > 0;
    }

    void stepValue(int delta, boolean coarse) {
        applyState(HdrCalibrationStore.step(currentStep, volume, delta, coarse));
    }

    void resetCurrentStep() {
        applyState(HdrCalibrationStore.resetStep(currentStep, volume));
    }

    void goNextOrSave() {
        if (currentStep < HdrCalibrationStore.STEP_MAX_FULL_FRAME) {
            currentStep++;
            applyState(HdrCalibrationStore.pattern(currentStep, volume));
            return;
        }
        HdrCalibrationStore.save(this, displayId, displayLabel, volume);
        hasSavedCalibration = true;
        Toast.makeText(this, getString(R.string.hdr_calibration_saved_toast, volume.summary()),
                Toast.LENGTH_SHORT).show();
        setResult(RESULT_OK);
        finish();
    }

    void goBackOrCancel() {
        if (currentStep > HdrCalibrationStore.STEP_MIN_LUMINANCE) {
            currentStep--;
            applyState(HdrCalibrationStore.pattern(currentStep, volume));
            return;
        }
        setResult(RESULT_CANCELED);
        finish();
    }

    void clearSavedCalibration() {
        HdrCalibrationStore.clear(this, displayId);
        hasSavedCalibration = false;
        volume = HdrCalibrationStore.Volume.DEFAULT;
        applyState(HdrCalibrationStore.pattern(currentStep, volume));
        Toast.makeText(this, R.string.hdr_calibration_cleared_toast, Toast.LENGTH_SHORT).show();
    }

    private void applyState(HdrCalibrationStore.PatternState next) {
        if (next == null) return;
        this.pattern = next;
        this.currentStep = next.step;
        this.volume = next.volume;
        patternView.setPatternState(next);

        stepBadge.setText(getString(R.string.hdr_calibration_step_badge, currentStep + 1));
        switch (currentStep) {
            case HdrCalibrationStore.STEP_MIN_LUMINANCE:
                stepTitle.setText(R.string.hdr_calibration_step_min_title);
                stepHint.setText(R.string.hdr_calibration_step_min_hint);
                valueReadout.setText(getString(R.string.hdr_calibration_nits_fine, volume.minNits()));
                break;
            case HdrCalibrationStore.STEP_PEAK_LUMINANCE:
                stepTitle.setText(R.string.hdr_calibration_step_peak_title);
                stepHint.setText(R.string.hdr_calibration_step_peak_hint);
                valueReadout.setText(getString(R.string.hdr_calibration_nits_int, volume.peakNits));
                break;
            default:
                stepTitle.setText(R.string.hdr_calibration_step_fall_title);
                stepHint.setText(R.string.hdr_calibration_step_fall_hint);
                valueReadout.setText(getString(R.string.hdr_calibration_nits_int, volume.maxFallNits));
                break;
        }
        pqReadout.setText(getString(R.string.hdr_calibration_pq_code, next.outerPatch.pq10));
        summaryReadout.setText(volume.summary());

        updatingSlider = true;
        int span = Math.max(1, next.maxRaw - next.minRaw);
        valueSlider.setMax(span);
        valueSlider.setProgress(Math.max(0, Math.min(span, next.currentRaw - next.minRaw)));
        updatingSlider = false;

        btnBack.setText(currentStep == HdrCalibrationStore.STEP_MIN_LUMINANCE
                ? R.string.hdr_calibration_cancel : R.string.hdr_calibration_previous);
        btnNext.setText(currentStep == HdrCalibrationStore.STEP_MAX_FULL_FRAME
                ? R.string.hdr_calibration_save : R.string.hdr_calibration_next);
        btnClear.setVisibility(hasSavedCalibration ? View.VISIBLE : View.GONE);
    }

    int currentStep() {
        return currentStep;
    }

    HdrCalibrationStore.Volume currentVolume() {
        return volume;
    }

    HdrCalibrationStore.PatternState currentPattern() {
        return pattern;
    }
}
