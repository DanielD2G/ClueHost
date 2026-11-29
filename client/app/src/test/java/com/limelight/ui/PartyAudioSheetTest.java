package com.limelight.ui;

import android.app.Activity;
import android.media.AudioDeviceInfo;

import com.limelight.R;
import com.limelight.binding.audio.MicRoute;
import com.limelight.nativeapi.NativePartyAudio;
import com.limelight.nativeapi.NativePartyAudio.DuckingLevel;
import com.limelight.nativeapi.NativePartyAudio.HostOutput;
import com.limelight.nativeapi.NativePartyAudio.HostOutputMode;
import com.limelight.nativeapi.NativePartyAudio.OwnMix;
import com.limelight.nativeapi.NativePartyAudio.SlotMix;
import com.limelight.nativeapi.NativePartyAudio.State;
import com.limelight.nvstream.http.ComputerDetails;
import com.limelight.nvstream.http.HostCapabilities;
import com.limelight.nvstream.http.NvApp;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.annotation.Config;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;

import static org.junit.Assert.*;

/**
 * Unit and Robolectric tests for {@link PartyAudioSheet} and {@link NativePartyAudio}: capability
 * gating, owner vs guest PC speaker output enablement, self-slot exclusion, 5% D-pad stepping,
 * pan formatting, classic BT A2DP guard notice, binary 0x554C StateSync merge, and zero stream blur.
 */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 29)
public class PartyAudioSheetTest {

    private static State sampleState(boolean callerIsOwner, boolean configurable) {
        List<SlotMix> slots = Arrays.asList(
                new SlotMix(1, "Living Room Handheld", true, callerIsOwner, true, false, false, 100, 0),
                new SlotMix(2, "Guest Phone", false, !callerIsOwner, true, true, false, 110, -45));
        return new State(
                12,
                true,
                null,
                callerIsOwner ? 1 : 2,
                callerIsOwner,
                new HostOutput(HostOutputMode.REMOTE_ONLY, configurable, "Living Room TV", null, null),
                new OwnMix(85, 120, DuckingLevel.SUBTLE, false),
                slots);
    }

    @Test
    public void ownerAndGuestPermissionsFollowPolicy() {
        State owner = sampleState(true, true);
        assertTrue(PartyAudioSheet.canEditOwnMix(owner));
        assertTrue(PartyAudioSheet.canToggleHostOutput(owner));

        State ownerUnavailable = sampleState(true, false);
        assertTrue(PartyAudioSheet.canEditOwnMix(ownerUnavailable));
        assertFalse(PartyAudioSheet.canToggleHostOutput(ownerUnavailable));

        State guest = sampleState(false, true);
        assertTrue(PartyAudioSheet.canEditOwnMix(guest));
        assertFalse(PartyAudioSheet.canToggleHostOutput(guest));

        State idle = new State(1, false, "no_session", 0, false,
                new HostOutput(HostOutputMode.REMOTE_ONLY, false, null, null, null),
                new OwnMix(100, 100, DuckingLevel.OFF, false), Collections.emptyList());
        assertFalse(PartyAudioSheet.canEditOwnMix(idle));
        assertFalse(PartyAudioSheet.canToggleHostOutput(idle));
    }

    @Test
    public void selfSlotHidesMuteAndSpatialControls() {
        State owner = sampleState(true, true);
        assertFalse(PartyAudioSheet.slotControlsVisible(owner.slots.get(0)));
        assertTrue(PartyAudioSheet.slotControlsVisible(owner.slots.get(1)));
    }

    @Test
    public void slidersStepByFivePercentAndFormatPanBadges() {
        assertEquals(90, PartyAudioSheet.stepPercent(85, 1, 100));
        assertEquals(100, PartyAudioSheet.stepPercent(98, 1, 100));
        assertEquals(0, PartyAudioSheet.stepPercent(2, -1, 100));
        assertEquals(200, PartyAudioSheet.stepPercent(198, 1, 200));

        assertEquals(-50, PartyAudioSheet.stepPan(-45, -1));
        assertEquals(100, PartyAudioSheet.stepPan(98, 1));
        assertEquals(-100, PartyAudioSheet.stepPan(-98, -1));

        assertEquals("C", PartyAudioSheet.panLabel(0));
        assertEquals("L 45%", PartyAudioSheet.panLabel(-45));
        assertEquals("R 100%", PartyAudioSheet.panLabel(100));
    }

    @Test
    public void wireStateSyncMergesLiveValuesWhilePreservingNames() {
        State initial = sampleState(true, true);
        ByteBuffer buf = ByteBuffer.allocate(24 + 2 * 12).order(ByteOrder.LITTLE_ENDIAN);
        buf.put(0, (byte) 1); // version
        buf.put(1, (byte) 4); // StateSync
        buf.putShort(2, (short) ((1 << 1) | (1 << 2) | (1 << 3))); // ducking + couch_mirror + active
        buf.putInt(4, 15); // revision
        buf.putShort(8, (short) 24576); // 75% game gain
        buf.putShort(10, (short) 49152); // 150% voice gain
        buf.putShort(12, (short) 8231); // Clear (-12 dB)
        buf.put(20, (byte) 2); // 2 slots
        // Slot 1 (self, owner, mic active)
        buf.putInt(24, 1);
        buf.putShort(28, (short) ((1 << 2) | (1 << 3) | (1 << 4)));
        buf.putShort(30, (short) 32768);
        buf.putShort(32, (short) 0);
        // Slot 2 (guest, speaking, muted for me, panned right)
        buf.putInt(36, 2);
        buf.putShort(40, (short) ((1 << 0) | (1 << 1) | (1 << 4)));
        buf.putShort(42, (short) 39322); // ~120%
        buf.putShort(44, (short) 16384); // +50%

        State merged = NativePartyAudio.applyWireStateSync(initial, buf.array());
        assertNotNull(merged);
        assertEquals(15, merged.revision);
        assertTrue(merged.active);
        assertEquals(75, merged.ownMix.gameVolumePct);
        assertEquals(150, merged.ownMix.voiceVolumePct);
        assertEquals(DuckingLevel.CLEAR, merged.ownMix.ducking);
        assertEquals(HostOutputMode.COUCH_MIRROR, merged.hostOutput.mode);
        assertEquals("Living Room TV", merged.hostOutput.endpointName);
        assertEquals("Living Room Handheld", merged.slots.get(0).deviceName);
        assertEquals("Guest Phone", merged.slots.get(1).deviceName);
        assertTrue(merged.slots.get(1).mutedForMe);
        assertTrue(merged.slots.get(1).speaking);
        assertEquals(50, merged.slots.get(1).pan);
    }

    @Test
    public void sheetUsesZeroBackdropBlurAndHonorsClassicBtA2dpNotice() {
        Activity activity = Robolectric.buildActivity(Activity.class).create().get();
        activity.setTheme(R.style.AppTheme);
        boolean btGuard = MicRoute.isClassicA2dpVoiceGuardActive(
                new int[] {AudioDeviceInfo.TYPE_BLUETOOTH_A2DP},
                new int[] {AudioDeviceInfo.TYPE_BUILTIN_MIC, AudioDeviceInfo.TYPE_BLUETOOTH_SCO},
                false);
        assertTrue(btGuard);

        PartyAudioSheet sheet = new PartyAudioSheet(activity, null, btGuard);
        sheet.showState(sampleState(true, true));
        ActionSheet dialog = sheet.dialog();
        assertFalse("PartyAudioSheet must use non-panel ActionSheet with zero blur window", dialog.isPanel());
        assertNull("PartyAudioSheet must never create a live MenuBlurWindow", dialog.blurWindow());
    }

    @Test
    public void streamMenuOffersPartyMixOnlyWhenFlaggedOnStreamRole() {
        ComputerDetails host = new ComputerDetails();
        host.name = "Host PC";
        host.caps = HostCapabilities.UNKNOWN;
        StreamMenu.Options options = new StreamMenu.Options(NvApp.Role.STREAM, host);
        options.partyAudioOffered = false;
        assertFalse(StreamMenu.mainPage(options).stream().anyMatch(e -> e.item == StreamMenu.Item.PARTY_MIX));

        options.partyAudioOffered = true;
        assertTrue(StreamMenu.mainPage(options).stream().anyMatch(e -> e.item == StreamMenu.Item.PARTY_MIX));

        StreamMenu.Options monitor = new StreamMenu.Options(NvApp.Role.REMOTE_MONITOR, host);
        monitor.partyAudioOffered = true;
        assertFalse(StreamMenu.mainPage(monitor).stream().anyMatch(e -> e.item == StreamMenu.Item.PARTY_MIX));
    }
}
