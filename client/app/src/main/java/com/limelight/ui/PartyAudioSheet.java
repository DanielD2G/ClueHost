package com.limelight.ui;

import android.app.Activity;
import android.content.Context;
import android.widget.LinearLayout;
import android.widget.TextView;

import com.google.android.material.button.MaterialButton;
import com.google.android.material.slider.Slider;
import com.limelight.LimeLog;
import com.limelight.R;
import com.limelight.nativeapi.KnownCapabilities;
import com.limelight.nativeapi.NativePartyAudio;
import com.limelight.nativeapi.NativePartyAudio.DuckingLevel;
import com.limelight.nativeapi.NativePartyAudio.HostOutputMode;
import com.limelight.nativeapi.NativePartyAudio.OwnMix;
import com.limelight.nativeapi.NativePartyAudio.SlotMix;
import com.limelight.nativeapi.NativePartyAudio.State;
import com.limelight.nvstream.http.ComputerDetails;
import com.limelight.nvstream.http.HostCapabilities;

import org.json.JSONException;

import java.util.Locale;

/**
 * Couch Party Audio sheet opened from the Control Center Audio module.
 *
 * <p>Uses a standard {@link ActionSheet} with zero backdrop blur so adjusting game/voice balance,
 * ducking, per-guest volume/pan, or owner PC speaker output adds no GPU composition cost during
 * active stream decode/present. All sliders step in 5% increments for D-pad and touch parity.
 */
public final class PartyAudioSheet {
    public static final int STEP_PCT = 5;

    /** Callback sink wired to {@code 0x554C} control sends (20 Hz coalesced) or Native API fallback. */
    public interface Callbacks {
        void onOwnMixChanged(OwnMix mix, boolean continuous);
        void onSlotChanged(SlotMix slot, boolean continuous);
        void onHostOutputChanged(boolean couchMirror);
        void onClosed();
    }

    private final Context context;
    private final ActionSheet sheet;
    private final LinearLayout root;
    private final Callbacks callbacks;
    private State state;
    private boolean classicBtA2dpGuardActive;
    private String errorMessage;
    private boolean loading = true;
    private int activeDrags;

    public PartyAudioSheet(Activity activity, Callbacks callbacks, boolean classicBtA2dpGuardActive) {
        this.context = activity;
        this.callbacks = callbacks;
        this.classicBtA2dpGuardActive = classicBtA2dpGuardActive;
        // Plain ActionSheet (panel = false): crisp tinted surface, zero live backdrop blur over stream.
        this.sheet = new ActionSheet(activity, activity.getString(R.string.party_audio_title));
        this.root = sheet.addGroup();
        this.sheet.setOnClosed(() -> {
            if (callbacks != null) callbacks.onClosed();
        });
        rebuild();
    }

    public ActionSheet dialog() {
        return sheet;
    }

    public State currentState() {
        return state;
    }

    public void showState(State nextState) {
        this.state = nextState;
        this.loading = false;
        this.errorMessage = null;
        if (activeDrags == 0) rebuild();
    }

    public void showError(String message) {
        this.loading = false;
        this.errorMessage = message;
        if (activeDrags == 0) rebuild();
    }

    public void setClassicBtA2dpGuardActive(boolean active) {
        if (this.classicBtA2dpGuardActive != active) {
            this.classicBtA2dpGuardActive = active;
            if (activeDrags == 0) rebuild();
        }
    }

    /** Whether {@code host} offers Couch Party Audio via {@link HostCapabilities.Feature#PARTY_AUDIO}. */
    public static boolean hostOffers(ComputerDetails host) {
        if (host == null || host.caps == null) return false;
        if (host.caps.has(HostCapabilities.Feature.PARTY_AUDIO)) return true;
        String known = KnownCapabilities.of(host.uuid);
        if (known == null) return false;
        try {
            return host.caps.withNativeCapabilities(known).has(HostCapabilities.Feature.PARTY_AUDIO);
        } catch (JSONException e) {
            LimeLog.warning("Party Audio: unreadable native capabilities: " + e.getMessage());
            return false;
        }
    }

    /** Whether the caller can edit their own game/voice balance and per-guest mix controls. */
    public static boolean canEditOwnMix(State state) {
        return state != null && state.active;
    }

    /** Whether the PC speaker mirror toggle is interactive (owner + configurable + active session). */
    public static boolean canToggleHostOutput(State state) {
        return state != null && state.active && state.callerIsOwner
                && state.hostOutput != null && state.hostOutput.configurable;
    }

    /** Self slots never expose mute-for-me, voice gain, or stereo pan controls (anti-echo invariant). */
    public static boolean slotControlsVisible(SlotMix slot) {
        return slot != null && !slot.isSelf;
    }

    /** Compact directional pan badge matching desktop Nightjar ({@code L}, {@code C}, {@code R}). */
    public static String panLabel(int pan) {
        int clamped = Math.max(-100, Math.min(100, pan));
        if (clamped == 0) return "C";
        if (clamped < 0) return String.format(Locale.ROOT, "L %d%%", -clamped);
        return String.format(Locale.ROOT, "R %d%%", clamped);
    }

    /** Steps a percentage volume in 5% increments clamped to {@code [0, maxPct]}. */
    public static int stepPercent(int current, int deltaSteps, int maxPct) {
        return Math.max(0, Math.min(maxPct, current + deltaSteps * STEP_PCT));
    }

    /** Steps stereo pan in 5% increments clamped to {@code [-100, 100]}. */
    public static int stepPan(int current, int deltaSteps) {
        return Math.max(-100, Math.min(100, current + deltaSteps * STEP_PCT));
    }

    private void rebuild() {
        root.removeAllViews();
        if (classicBtA2dpGuardActive) {
            sheet.addNote(root, context.getString(R.string.party_audio_bt_a2dp_notice), false);
        }
        if (state == null) {
            if (errorMessage != null && !errorMessage.isEmpty()) {
                sheet.addNote(root, errorMessage, true);
            } else {
                sheet.addNote(root, context.getString(loading
                        ? R.string.party_audio_loading : R.string.party_audio_waiting), false);
            }
            return;
        }

        boolean ownEditable = canEditOwnMix(state);
        buildOwnMixSection(ownEditable);
        if (!state.slots.isEmpty()) {
            buildParticipantsSection(ownEditable);
        }
        buildHostOutputSection();

        if (errorMessage != null && !errorMessage.isEmpty()) {
            sheet.addNote(root, errorMessage, true);
        }
    }

    private LinearLayout addRowGroupInRoot() {
        LinearLayout group = new LinearLayout(sheet.getContext());
        group.setOrientation(LinearLayout.VERTICAL);
        ActionSheet.styleRowGroup(group);
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        int sp = sheet.spacing();
        params.setMargins(sp, sp / 2, sp, sp / 2);
        root.addView(group, params);
        return group;
    }

    private void buildOwnMixSection(boolean editable) {
        OwnMix mix = state.ownMix;
        LinearLayout group = addRowGroupInRoot();
        addPercentSlider(group, context.getString(R.string.party_audio_game_volume),
                mix.gameVolumePct, 100, editable, (pct, continuous) -> {
                    OwnMix next = new OwnMix(pct, state.ownMix.voiceVolumePct, state.ownMix.ducking, state.ownMix.muted);
                    state = state.withOwnMix(next);
                    if (callbacks != null) callbacks.onOwnMixChanged(next, continuous);
                });
        addPercentSlider(group, context.getString(R.string.party_audio_voice_volume),
                mix.voiceVolumePct, 200, editable, (pct, continuous) -> {
                    OwnMix next = new OwnMix(state.ownMix.gameVolumePct, pct, state.ownMix.ducking, state.ownMix.muted);
                    state = state.withOwnMix(next);
                    if (callbacks != null) callbacks.onOwnMixChanged(next, continuous);
                });

        sheet.addSection(root, R.string.party_audio_ducking);
        LinearLayout duckRow = sheet.addToggleRow(root);
        addDuckingChoice(duckRow, R.string.party_audio_ducking_off, DuckingLevel.OFF, mix.ducking, editable);
        addDuckingChoice(duckRow, R.string.party_audio_ducking_subtle, DuckingLevel.SUBTLE, mix.ducking, editable);
        addDuckingChoice(duckRow, R.string.party_audio_ducking_clear, DuckingLevel.CLEAR, mix.ducking, editable);

        MaterialButton muteVoices = sheet.addAction(root,
                mix.muted ? R.drawable.ic_mic_off : R.drawable.ic_speaker,
                context.getString(R.string.party_audio_mute_voices));
        StreamMenuCatalog.markToggleRow(muteVoices, mix.muted);
        muteVoices.setEnabled(editable);
        muteVoices.setOnClickListener(v -> {
            OwnMix next = new OwnMix(state.ownMix.gameVolumePct, state.ownMix.voiceVolumePct,
                    state.ownMix.ducking, !state.ownMix.muted);
            state = state.withOwnMix(next);
            if (callbacks != null) callbacks.onOwnMixChanged(next, false);
            rebuild();
        });
    }

    private void addDuckingChoice(LinearLayout row, int labelRes, DuckingLevel level,
                                  DuckingLevel current, boolean editable) {
        MaterialButton btn = sheet.addToggle(row, R.drawable.ic_tune, context.getString(labelRes), current == level);
        btn.setEnabled(editable);
        btn.setOnClickListener(v -> {
            if (state.ownMix.ducking == level) {
                btn.setChecked(true);
                return;
            }
            OwnMix next = new OwnMix(state.ownMix.gameVolumePct, state.ownMix.voiceVolumePct,
                    level, state.ownMix.muted);
            state = state.withOwnMix(next);
            if (callbacks != null) callbacks.onOwnMixChanged(next, false);
            rebuild();
        });
    }

    private void buildParticipantsSection(boolean editable) {
        sheet.addSection(root, R.string.party_audio_participants);
        for (SlotMix slot : state.slots) {
            StringBuilder title = new StringBuilder(slot.deviceName);
            if (slot.isOwner) title.append(" · ").append(context.getString(R.string.party_audio_badge_host));
            if (slot.isSelf) title.append(" · ").append(context.getString(R.string.party_audio_badge_you));
            String status = slot.speaking
                    ? context.getString(R.string.party_audio_speaking)
                    : !slot.micActive ? context.getString(R.string.party_audio_no_mic) : "";
            sheet.addInfo(root, title.toString(), status);
            if (!slotControlsVisible(slot)) continue;

            MaterialButton muteSlot = sheet.addAction(root,
                    slot.mutedForMe ? R.drawable.ic_mic_off : R.drawable.ic_mic,
                    context.getString(R.string.party_audio_mute_for_me));
            StreamMenuCatalog.markToggleRow(muteSlot, slot.mutedForMe);
            muteSlot.setEnabled(editable);
            muteSlot.setOnClickListener(v -> {
                SlotMix next = slot.withOverrides(!slot.mutedForMe, slot.volumePct, slot.pan);
                state = state.withSlot(next);
                if (callbacks != null) callbacks.onSlotChanged(next, false);
                rebuild();
            });

            LinearLayout slotGroup = addRowGroupInRoot();
            boolean sliderEnabled = editable && !slot.mutedForMe;
            addPercentSlider(slotGroup, context.getString(R.string.party_audio_voice_volume),
                    slot.volumePct, 200, sliderEnabled, (pct, continuous) -> {
                        SlotMix current = findSlot(slot.slotId, slot);
                        SlotMix next = current.withOverrides(current.mutedForMe, pct, current.pan);
                        state = state.withSlot(next);
                        if (callbacks != null) callbacks.onSlotChanged(next, continuous);
                    });
            addPanSlider(slotGroup, context.getString(R.string.party_audio_stereo_pan),
                    slot.pan, sliderEnabled, (pan, continuous) -> {
                        SlotMix current = findSlot(slot.slotId, slot);
                        SlotMix next = current.withOverrides(current.mutedForMe, current.volumePct, pan);
                        state = state.withSlot(next);
                        if (callbacks != null) callbacks.onSlotChanged(next, continuous);
                    });
        }
    }

    private void buildHostOutputSection() {
        sheet.addSection(root, R.string.party_audio_pc_speakers);
        boolean mirror = state.hostOutput != null && state.hostOutput.mode == HostOutputMode.COUCH_MIRROR;
        boolean editable = canToggleHostOutput(state);
        MaterialButton toggle = sheet.addAction(root, R.drawable.ic_speaker,
                context.getString(R.string.party_audio_play_pc_speakers));
        StreamMenuCatalog.markToggleRow(toggle, mirror);
        toggle.setEnabled(editable);
        toggle.setOnClickListener(v -> {
            boolean nextMirror = state.hostOutput.mode != HostOutputMode.COUCH_MIRROR;
            state = state.withHostOutputMode(nextMirror ? HostOutputMode.COUCH_MIRROR : HostOutputMode.REMOTE_ONLY);
            if (callbacks != null) callbacks.onHostOutputChanged(nextMirror);
            rebuild();
        });
        if (state.hostOutput != null && state.hostOutput.endpointName != null && editable) {
            sheet.addNote(root, state.hostOutput.endpointName, false);
        }
        if (state.hostOutput != null && state.hostOutput.message != null && !state.hostOutput.message.isEmpty()) {
            sheet.addNote(root, state.hostOutput.message, false);
        } else if (!state.callerIsOwner) {
            sheet.addNote(root, context.getString(R.string.party_audio_owner_only_note), false);
        } else if (!editable) {
            sheet.addNote(root, context.getString(R.string.party_audio_pc_speakers_unavailable), false);
        }
    }

    private SlotMix findSlot(int slotId, SlotMix fallback) {
        if (state != null) {
            for (SlotMix s : state.slots) {
                if (s.slotId == slotId) return s;
            }
        }
        return fallback;
    }

    private interface ValueSink {
        void accept(int value, boolean continuous);
    }

    private void addPercentSlider(LinearLayout group, String label, int initialPct, int maxPct,
                                  boolean enabled, ValueSink sink) {
        StepSlider slider = new StepSlider(sheet.getContext());
        int steps = maxPct / STEP_PCT;
        slider.setMax(steps);
        slider.setKeyStep(1);
        slider.setPosition(Math.max(0, Math.min(steps, Math.round(initialPct / (float) STEP_PCT))));
        slider.showValueAboveOnly();
        slider.setEnabled(enabled);
        slider.setPositionText(pos -> (pos * STEP_PCT) + "%");
        TextView valueView = sheet.addSliderRow(group, label, initialPct + "%", slider);
        slider.setOnPositionChangeListener((s, pos) -> {
            int pct = pos * STEP_PCT;
            valueView.setText(pct + "%");
            sink.accept(pct, s.isTouching());
        });
        slider.addOnSliderTouchListener(new Slider.OnSliderTouchListener() {
            @Override public void onStartTrackingTouch(Slider s) { activeDrags++; }
            @Override public void onStopTrackingTouch(Slider s) {
                activeDrags = Math.max(0, activeDrags - 1);
                sink.accept(slider.getPosition() * STEP_PCT, false);
            }
        });
    }

    private void addPanSlider(LinearLayout group, String label, int initialPan, boolean enabled,
                              ValueSink sink) {
        StepSlider slider = new StepSlider(sheet.getContext());
        int steps = 200 / STEP_PCT; // 40 steps: 0 -> -100%, 20 -> 0% (C), 40 -> +100%
        slider.setMax(steps);
        slider.setKeyStep(1);
        slider.setPosition(Math.max(0, Math.min(steps, Math.round((initialPan + 100) / (float) STEP_PCT))));
        slider.showValueAboveOnly();
        slider.setEnabled(enabled);
        slider.setPositionText(pos -> panLabel(pos * STEP_PCT - 100));
        TextView valueView = sheet.addSliderRow(group, label, panLabel(initialPan), slider);
        slider.setOnPositionChangeListener((s, pos) -> {
            int pan = pos * STEP_PCT - 100;
            valueView.setText(panLabel(pan));
            sink.accept(pan, s.isTouching());
        });
        slider.addOnSliderTouchListener(new Slider.OnSliderTouchListener() {
            @Override public void onStartTrackingTouch(Slider s) { activeDrags++; }
            @Override public void onStopTrackingTouch(Slider s) {
                activeDrags = Math.max(0, activeDrags - 1);
                sink.accept(slider.getPosition() * STEP_PCT - 100, false);
            }
        });
    }
}
