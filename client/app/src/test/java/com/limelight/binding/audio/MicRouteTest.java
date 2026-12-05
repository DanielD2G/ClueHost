package com.limelight.binding.audio;

import android.media.AudioDeviceInfo;

import org.junit.Test;

import static org.junit.Assert.assertEquals;

/** The microphone choice under Bluetooth headphones: stereo A2DP never drops to hands-free. */
public class MicRouteTest {
    private static final int[] PHONE_MICS = {AudioDeviceInfo.TYPE_BUILTIN_MIC, AudioDeviceInfo.TYPE_BLUETOOTH_SCO};
    private static final int[] A2DP = {AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_BLUETOOTH_A2DP};

    @Test public void classicBluetoothHeadphonesRecordFromTheBuiltInMicrophone() {
        assertEquals(AudioDeviceInfo.TYPE_BUILTIN_MIC, MicRoute.preferredInput(A2DP, PHONE_MICS, false));
        assertEquals(AudioDeviceInfo.TYPE_BUILTIN_MIC, MicRoute.preferredInput(
                new int[] {AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, AudioDeviceInfo.TYPE_BLUETOOTH_SCO}, PHONE_MICS, false));
    }

    @Test public void anLeAudioHeadsetKeepsItsOwnMicrophone() {
        assertEquals(0, MicRoute.preferredInput(
                new int[] {AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, MicRoute.TYPE_BLE_HEADSET}, PHONE_MICS, false));
        assertEquals(0, MicRoute.preferredInput(A2DP,
                new int[] {AudioDeviceInfo.TYPE_BUILTIN_MIC, MicRoute.TYPE_BLE_HEADSET}, false));
        assertEquals(0, MicRoute.preferredInput(
                new int[] {AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, MicRoute.TYPE_BLE_SPEAKER}, PHONE_MICS, false));
        assertEquals(0, MicRoute.preferredInput(
                new int[] {AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, MicRoute.TYPE_BLE_BROADCAST}, PHONE_MICS, false));
    }

    @Test public void androidKeepsItsChoiceWithoutClassicBluetoothHeadphones() {
        assertEquals(0, MicRoute.preferredInput(new int[] {AudioDeviceInfo.TYPE_BUILTIN_SPEAKER}, PHONE_MICS, false));
        assertEquals(0, MicRoute.preferredInput(new int[] {AudioDeviceInfo.TYPE_WIRED_HEADPHONES}, PHONE_MICS, false));
        assertEquals(0, MicRoute.preferredInput(new int[] {AudioDeviceInfo.TYPE_BLUETOOTH_SCO}, PHONE_MICS, false));
        assertEquals(0, MicRoute.preferredInput(new int[0], new int[0], false));
    }

    @Test public void aPluggedInMicrophoneOrACallWins() {
        assertEquals(0, MicRoute.preferredInput(A2DP,
                new int[] {AudioDeviceInfo.TYPE_BUILTIN_MIC, AudioDeviceInfo.TYPE_USB_HEADSET}, false));
        assertEquals(0, MicRoute.preferredInput(A2DP,
                new int[] {AudioDeviceInfo.TYPE_BUILTIN_MIC, AudioDeviceInfo.TYPE_WIRED_HEADSET}, false));
        assertEquals(0, MicRoute.preferredInput(A2DP, PHONE_MICS, true));
    }

    @Test public void noBuiltInMicrophoneLeavesTheChoiceToAndroid() {
        assertEquals(0, MicRoute.preferredInput(A2DP, new int[] {AudioDeviceInfo.TYPE_BLUETOOTH_SCO}, false));
    }

    @Test public void anInternalEchoReferencePortStillPicksTheBuiltInMicrophone() {
        assertEquals(28, MicRoute.TYPE_ECHO_REFERENCE);
        assertEquals(AudioDeviceInfo.TYPE_BUILTIN_MIC, MicRoute.preferredInput(A2DP,
                new int[] {AudioDeviceInfo.TYPE_BUILTIN_MIC, AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
                        MicRoute.TYPE_ECHO_REFERENCE}, false));
        assertEquals(0, MicRoute.preferredInput(A2DP, new int[] {MicRoute.TYPE_ECHO_REFERENCE}, false));
    }

    @Test public void classicA2dpVoiceGuardHelperMatchesPreferredInput() {
        org.junit.Assert.assertTrue(MicRoute.isClassicA2dpVoiceGuardActive(A2DP, PHONE_MICS, false));
        org.junit.Assert.assertFalse(MicRoute.isClassicA2dpVoiceGuardActive(
                new int[] {AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, MicRoute.TYPE_BLE_HEADSET}, PHONE_MICS, false));
        org.junit.Assert.assertFalse(MicRoute.isClassicA2dpVoiceGuardActive(
                new int[] {AudioDeviceInfo.TYPE_WIRED_HEADPHONES}, PHONE_MICS, false));
    }

    @Test public void resolveInputProtectsA2dpByDefaultAndRespectsExplicitModesAndBluetoothOptIn() {
        MicRoute.InputDeviceSnapshot builtIn = new MicRoute.InputDeviceSnapshot(1, AudioDeviceInfo.TYPE_BUILTIN_MIC, "Phone Mic");
        MicRoute.InputDeviceSnapshot wired = new MicRoute.InputDeviceSnapshot(2, AudioDeviceInfo.TYPE_WIRED_HEADSET, "Wired Headset");
        MicRoute.InputDeviceSnapshot usb = new MicRoute.InputDeviceSnapshot(3, AudioDeviceInfo.TYPE_USB_DEVICE, "USB Condenser");
        MicRoute.InputDeviceSnapshot sco = new MicRoute.InputDeviceSnapshot(4, AudioDeviceInfo.TYPE_BLUETOOTH_SCO, "Classic BT Buds");
        MicRoute.InputDeviceSnapshot ble = new MicRoute.InputDeviceSnapshot(5, MicRoute.TYPE_BLE_HEADSET, "LE Audio Headset");

        // Default AUTO + allowBluetoothMic=false under classic A2DP -> built-in mic with A2DP guard active.
        MicRoute.Resolution autoSafe = MicRoute.resolveInput(
                MicRoute.InputMode.AUTO, false, A2DP, new MicRoute.InputDeviceSnapshot[]{builtIn, sco}, false);
        assertEquals(1, autoSafe.deviceId);
        assertEquals(MicRoute.InputMode.BUILTIN, autoSafe.resolvedCategory);
        org.junit.Assert.assertTrue(autoSafe.a2dpGuardActive);
        org.junit.Assert.assertFalse(autoSafe.needsBluetoothSco);

        // Explicit BLUETOOTH with allowBluetoothMic=false and only classic SCO -> blocked by policy, falls back safely.
        MicRoute.Resolution btBlocked = MicRoute.resolveInput(
                MicRoute.InputMode.BLUETOOTH, false, A2DP, new MicRoute.InputDeviceSnapshot[]{builtIn, sco}, false);
        org.junit.Assert.assertTrue(btBlocked.bluetoothBlockedByPolicy);
        org.junit.Assert.assertTrue(btBlocked.fallbackUsed);
        org.junit.Assert.assertFalse(btBlocked.needsBluetoothSco);
        assertEquals(1, btBlocked.deviceId);

        // Explicit BLUETOOTH with allowBluetoothMic=true -> activates SCO when NOT in a call.
        MicRoute.Resolution btOptIn = MicRoute.resolveInput(
                MicRoute.InputMode.BLUETOOTH, true, A2DP, new MicRoute.InputDeviceSnapshot[]{builtIn, sco}, false);
        org.junit.Assert.assertFalse(btOptIn.bluetoothBlockedByPolicy);
        org.junit.Assert.assertTrue(btOptIn.needsBluetoothSco);
        assertEquals(4, btOptIn.deviceId);
        assertEquals("Classic BT Buds", btOptIn.productName);

        // Explicit BLUETOOTH with allowBluetoothMic=true while in a phone call -> must NOT hijack call SCO route.
        MicRoute.Resolution btInCall = MicRoute.resolveInput(
                MicRoute.InputMode.BLUETOOTH, true, A2DP, new MicRoute.InputDeviceSnapshot[]{builtIn, sco}, true);
        org.junit.Assert.assertFalse(btInCall.needsBluetoothSco);
        org.junit.Assert.assertTrue(btInCall.fallbackUsed);
        assertEquals(0, btInCall.deviceId);

        // AUTO with allowBluetoothMic=true also picks classic SCO when no higher-fidelity wired/USB/LE mic exists.
        MicRoute.Resolution autoOptIn = MicRoute.resolveInput(
                MicRoute.InputMode.AUTO, true, A2DP, new MicRoute.InputDeviceSnapshot[]{builtIn, sco}, false);
        org.junit.Assert.assertTrue(autoOptIn.needsBluetoothSco);
        assertEquals(4, autoOptIn.deviceId);

        // LE Audio headset stays stereo without needing classic Bluetooth SCO opt-in.
        MicRoute.Resolution leHeadset = MicRoute.resolveInput(
                MicRoute.InputMode.BLUETOOTH, false, A2DP, new MicRoute.InputDeviceSnapshot[]{builtIn, sco, ble}, false);
        org.junit.Assert.assertFalse(leHeadset.needsBluetoothSco);
        org.junit.Assert.assertFalse(leHeadset.bluetoothBlockedByPolicy);
        assertEquals(5, leHeadset.deviceId);

        // Explicit USB & WIRED modes select matching devices and fall back cleanly when absent.
        MicRoute.Resolution usbPick = MicRoute.resolveInput(
                MicRoute.InputMode.USB, false, A2DP, new MicRoute.InputDeviceSnapshot[]{builtIn, wired, usb, sco}, false);
        assertEquals(3, usbPick.deviceId);
        assertEquals(MicRoute.InputMode.USB, usbPick.resolvedCategory);

        MicRoute.Resolution wiredPick = MicRoute.resolveInput(
                MicRoute.InputMode.WIRED, false, A2DP, new MicRoute.InputDeviceSnapshot[]{builtIn, wired, sco}, false);
        assertEquals(2, wiredPick.deviceId);
        assertEquals(MicRoute.InputMode.WIRED, wiredPick.resolvedCategory);

        MicRoute.Resolution missingUsb = MicRoute.resolveInput(
                MicRoute.InputMode.USB, false, A2DP, new MicRoute.InputDeviceSnapshot[]{builtIn, sco}, false);
        org.junit.Assert.assertTrue(missingUsb.fallbackUsed);
        assertEquals(1, missingUsb.deviceId);
    }
}
