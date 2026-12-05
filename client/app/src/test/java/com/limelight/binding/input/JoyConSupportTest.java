/**
 * Unit tests for Nintendo Joy-Con Left+Right pairing state machine, stick axis mapping,
 * Linux BTN_DPAD_* scan-code fallback, and disconnect teardown.
 */
package com.limelight.binding.input;

import android.view.KeyEvent;
import android.view.MotionEvent;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.*;

public class JoyConSupportTest {

    @Test
    public void sideIdentificationMatchesOnlyFirstGenJoyCons() {
        assertEquals(JoyConPairing.Side.LEFT,
                JoyConPairing.sideFor(JoyConPairing.NINTENDO_VENDOR_ID, JoyConPairing.JOYCON_LEFT_PRODUCT_ID));
        assertEquals(JoyConPairing.Side.RIGHT,
                JoyConPairing.sideFor(JoyConPairing.NINTENDO_VENDOR_ID, JoyConPairing.JOYCON_RIGHT_PRODUCT_ID));
        // Switch Pro Controller (0x2009) and non-Nintendo controllers must never match.
        assertNull(JoyConPairing.sideFor(JoyConPairing.NINTENDO_VENDOR_ID, 0x2009));
        assertNull(JoyConPairing.sideFor(0x054c, JoyConPairing.JOYCON_LEFT_PRODUCT_ID));
    }

    @Test
    public void pairingCombinesUnambiguousPairAndTearsDownCleanly() {
        JoyConPairing pairing = new JoyConPairing();
        Map<Integer, JoyConPairing.Side> devices = new HashMap<>();
        devices.put(10, JoyConPairing.Side.LEFT);
        devices.put(20, JoyConPairing.Side.RIGHT);

        pairing.update(devices);
        assertEquals(1, pairing.pairCount());
        assertEquals(Integer.valueOf(20), pairing.partner(10));
        assertEquals(Integer.valueOf(10), pairing.partner(20));

        // Removing one half cleanly unlinks the surviving partner.
        Integer surviving = pairing.remove(10);
        assertEquals(Integer.valueOf(20), surviving);
        assertEquals(0, pairing.pairCount());
        assertNull(pairing.partner(10));
        assertNull(pairing.partner(20));
    }

    @Test
    public void pairingPreservesExistingPairAndRefusesAmbiguousUnpairedHalves() {
        JoyConPairing pairing = new JoyConPairing();
        Map<Integer, JoyConPairing.Side> firstPair = new HashMap<>();
        firstPair.put(1, JoyConPairing.Side.LEFT);
        firstPair.put(2, JoyConPairing.Side.RIGHT);
        pairing.update(firstPair);
        assertEquals(1, pairing.pairCount());

        // Add two extra Left Joy-Cons and one extra Right Joy-Con: ambiguous, so only pair (1,2) stays.
        Map<Integer, JoyConPairing.Side> crowded = new HashMap<>(firstPair);
        crowded.put(3, JoyConPairing.Side.LEFT);
        crowded.put(4, JoyConPairing.Side.LEFT);
        crowded.put(5, JoyConPairing.Side.RIGHT);
        pairing.update(crowded);
        assertEquals(1, pairing.pairCount());
        assertEquals(Integer.valueOf(2), pairing.partner(1));
        assertNull(pairing.partner(3));
        assertNull(pairing.partner(4));
        assertNull(pairing.partner(5));

        // Remove one extra Left so (3, 5) becomes unambiguous and forms a second pair.
        crowded.remove(4);
        pairing.update(crowded);
        assertEquals(2, pairing.pairCount());
        assertEquals(Integer.valueOf(5), pairing.partner(3));
        assertEquals(Integer.valueOf(3), pairing.partner(5));
    }

    @Test
    public void stickAxesPickExpectedVerticalPairs() {
        Set<Integer> leftAxes = new HashSet<>(Arrays.asList(MotionEvent.AXIS_X, MotionEvent.AXIS_Y));
        assertArrayEquals(new int[]{MotionEvent.AXIS_X, MotionEvent.AXIS_Y},
                JoyConMapping.stickAxes(JoyConPairing.Side.LEFT, leftAxes));

        Set<Integer> rightZ = new HashSet<>(Arrays.asList(MotionEvent.AXIS_Z, MotionEvent.AXIS_RZ));
        assertArrayEquals(new int[]{MotionEvent.AXIS_Z, MotionEvent.AXIS_RZ},
                JoyConMapping.stickAxes(JoyConPairing.Side.RIGHT, rightZ));

        Set<Integer> rightRx = new HashSet<>(Arrays.asList(MotionEvent.AXIS_RX, MotionEvent.AXIS_RY));
        assertArrayEquals(new int[]{MotionEvent.AXIS_RX, MotionEvent.AXIS_RY},
                JoyConMapping.stickAxes(JoyConPairing.Side.RIGHT, rightRx));

        Set<Integer> rightFallback = new HashSet<>(Arrays.asList(MotionEvent.AXIS_X, MotionEvent.AXIS_Y));
        assertArrayEquals(new int[]{MotionEvent.AXIS_X, MotionEvent.AXIS_Y},
                JoyConMapping.stickAxes(JoyConPairing.Side.RIGHT, rightFallback));

        assertNull(JoyConMapping.stickAxes(JoyConPairing.Side.LEFT, Collections.singleton(MotionEvent.AXIS_X)));
    }

    @Test
    public void leftDpadScanCodesAndRightVerticalSwapRemapCorrectly() {
        // Left Joy-Con BTN_DPAD_* scan codes remap even when combineEnabled is false.
        assertTrue(JoyConMapping.isLeftDpadScanCode(JoyConMapping.SCAN_BTN_DPAD_UP));
        assertTrue(JoyConMapping.isLeftDpadScanCode(JoyConMapping.SCAN_BTN_DPAD_RIGHT));
        assertFalse(JoyConMapping.isLeftDpadScanCode(0x130));

        assertEquals(KeyEvent.KEYCODE_DPAD_UP,
                JoyConMapping.remapKey(JoyConPairing.Side.LEFT, false, KeyEvent.KEYCODE_UNKNOWN, 0x220));
        assertEquals(KeyEvent.KEYCODE_DPAD_DOWN,
                JoyConMapping.remapKey(JoyConPairing.Side.LEFT, true, KeyEvent.KEYCODE_UNKNOWN, 0x221));
        assertEquals(KeyEvent.KEYCODE_DPAD_LEFT,
                JoyConMapping.remapKey(JoyConPairing.Side.LEFT, true, KeyEvent.KEYCODE_UNKNOWN, 0x222));
        assertEquals(KeyEvent.KEYCODE_DPAD_RIGHT,
                JoyConMapping.remapKey(JoyConPairing.Side.LEFT, true, KeyEvent.KEYCODE_UNKNOWN, 0x223));

        // Right Joy-Con swaps X <-> Y when combined, and keeps raw keys when uncombined.
        assertEquals(KeyEvent.KEYCODE_BUTTON_Y,
                JoyConMapping.remapKey(JoyConPairing.Side.RIGHT, true, KeyEvent.KEYCODE_BUTTON_X, 0));
        assertEquals(KeyEvent.KEYCODE_BUTTON_X,
                JoyConMapping.remapKey(JoyConPairing.Side.RIGHT, true, KeyEvent.KEYCODE_BUTTON_Y, 0));
        assertEquals(KeyEvent.KEYCODE_BUTTON_X,
                JoyConMapping.remapKey(JoyConPairing.Side.RIGHT, false, KeyEvent.KEYCODE_BUTTON_X, 0));

        // Motion source preference: Right Joy-Con only when combined with an active peer.
        JoyConMapping.DeviceState right = JoyConMapping.DeviceState.create(0x057e, 0x2007, true);
        JoyConMapping.DeviceState left = JoyConMapping.DeviceState.create(0x057e, 0x2006, true);
        assertNotNull(right);
        assertNotNull(left);
        assertTrue(right.preferMotionSource(true));
        assertFalse(right.preferMotionSource(false));
        assertFalse(left.preferMotionSource(true));
    }
}
