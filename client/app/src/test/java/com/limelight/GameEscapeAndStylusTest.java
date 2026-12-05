/**
 * Unit tests for Android Esc hold hardening (nightjar#291) and Android 14+ stylus button mapping
 * and deduplication (nightjar#283).
 */
package com.limelight;

import android.app.Application;
import android.app.Dialog;
import android.view.InputDevice;
import android.view.KeyEvent;

import com.limelight.binding.input.KeyboardTranslator;
import com.limelight.binding.input.StylusButtonMapper;
import com.limelight.binding.input.capture.InputCaptureProvider;
import com.limelight.nvstream.NvConnection;
import com.limelight.nvstream.StreamConfiguration;
import com.limelight.nvstream.http.ComputerDetails;
import com.limelight.nvstream.input.KeyboardPacket;
import com.limelight.nvstream.input.MouseButtonPacket;
import com.limelight.preferences.PreferenceConfiguration;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.annotation.Config;
import org.robolectric.util.ReflectionHelpers;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import static org.junit.Assert.*;

/**
 * Verifies ungrabbed Esc consumption/forwarding, composite folio Back protection, and Android 14+
 * stylus button customization + MotionEvent/KeyEvent deduplication.
 */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 34, application = Application.class,
        shadows = PcViewLifecycleTest.NoNativeMoonBridge.class,
        instrumentedPackages = "com.limelight.nvstream.jni")
public class GameEscapeAndStylusTest {

    @Test
    public void ungrabbedEscapeIsConsumedAndForwardedWhileConnectedWithoutDialog() {
        RecordingConn conn = new RecordingConn();
        Game game = createGame(conn);
        ReflectionHelpers.setField(game, "grabbedInput", false);
        ReflectionHelpers.setField(game, "connected", true);
        ReflectionHelpers.setField(game, "streamMenu", null);

        KeyEvent down = new KeyEvent(0, 10, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ESCAPE, 0, 0, -1, 0, 0, InputDevice.SOURCE_KEYBOARD);
        KeyEvent repeat = new KeyEvent(0, 20, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ESCAPE, 1, 0, -1, 0, 0, InputDevice.SOURCE_KEYBOARD);
        KeyEvent up = new KeyEvent(0, 30, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ESCAPE, 0, 0, -1, 0, 0, InputDevice.SOURCE_KEYBOARD);

        assertTrue("Esc down must be consumed even if pointer capture dropped", game.handleKeyDown(down));
        assertTrue("Esc repeat must be swallowed", game.handleKeyDown(repeat));
        assertTrue("Esc up must be consumed", game.handleKeyUp(up));
        assertFalse("Esc hold must not exit the Activity", game.isFinishing());

        short vkEsc = KeyboardTranslator.translateKeyCode(KeyEvent.KEYCODE_ESCAPE);
        assertEquals(Arrays.asList(vkEsc + ":down", vkEsc + ":up"), conn.keys);
    }

    @Test
    public void ungrabbedEscapePassesThroughWhenStreamMenuDialogIsOpen() {
        RecordingConn conn = new RecordingConn();
        Game game = createGame(conn);
        ReflectionHelpers.setField(game, "grabbedInput", false);
        ReflectionHelpers.setField(game, "connected", true);
        ReflectionHelpers.setField(game, "streamMenu", new Dialog(game));

        KeyEvent down = new KeyEvent(0, 10, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ESCAPE, 0, 0, -1, 0, 0, InputDevice.SOURCE_KEYBOARD);
        KeyEvent up = new KeyEvent(0, 20, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ESCAPE, 0, 0, -1, 0, 0, InputDevice.SOURCE_KEYBOARD);

        assertFalse("Esc must pass through while a dialog/Control Center is open", game.handleKeyDown(down));
        assertFalse(game.handleKeyUp(up));
        assertTrue(conn.keys.isEmpty());
    }

    @Test
    public void compositeKeyboardMouseFolioBackIsNotMisclassifiedAsMouseRightClick() {
        RecordingConn conn = new RecordingConn();
        Game game = createGame(conn);
        int composite = InputDevice.SOURCE_KEYBOARD | InputDevice.SOURCE_MOUSE;
        KeyEvent down = new KeyEvent(0, 10, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BACK, 0, 0, -1, 0, 0, composite);
        KeyEvent up = new KeyEvent(0, 20, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_BACK, 0, 0, -1, 0, 0, composite);

        game.handleKeyDown(down);
        game.handleKeyUp(up);
        assertTrue("Composite keyboard+mouse Back must not send mouse right-click", conn.mouseButtons.isEmpty());
    }

    @Test
    public void stylusButtonMapperHandlesDefaultsCustomMappingsDeduplicationAndRelease() {
        List<String> events = new ArrayList<>();
        StylusButtonMapper mapper = new StylusButtonMapper(new StylusButtonMapper.Dispatcher() {
            @Override public void sendMouseButton(byte button, boolean down) {
                events.add("mouse:" + button + ":" + (down ? "down" : "up"));
            }
            @Override public void sendKey(int keyCode, boolean down) {
                events.add("key:" + keyCode + ":" + (down ? "down" : "up"));
            }
            @Override public void sendShortcut(int... keyCodes) {
                events.add("shortcut:" + Arrays.toString(keyCodes));
            }
            @Override public void openControlCenter() {
                events.add("control_center");
            }
        });

        // All four Android 14+ stylus keycodes resolve cleanly.
        assertEquals(StylusButtonMapper.Button.PRIMARY, StylusButtonMapper.Button.fromKeyCode(308));
        assertEquals(StylusButtonMapper.Button.SECONDARY, StylusButtonMapper.Button.fromKeyCode(309));
        assertEquals(StylusButtonMapper.Button.TERTIARY, StylusButtonMapper.Button.fromKeyCode(310));
        assertEquals(StylusButtonMapper.Button.TAIL, StylusButtonMapper.Button.fromKeyCode(311));
        assertNull(StylusButtonMapper.Button.fromKeyCode(KeyEvent.KEYCODE_A));

        // Dual MotionEvent + KeyEvent delivery for PRIMARY barrel button must not double-fire.
        mapper.onMotionButton(StylusButtonMapper.Button.PRIMARY, true, StylusButtonMapper.VALUE_DEFAULT);
        mapper.onKeyButton(StylusButtonMapper.Button.PRIMARY, true, StylusButtonMapper.VALUE_DEFAULT);
        mapper.onKeyButton(StylusButtonMapper.Button.PRIMARY, false, StylusButtonMapper.VALUE_DEFAULT);
        mapper.onMotionButton(StylusButtonMapper.Button.PRIMARY, false, StylusButtonMapper.VALUE_DEFAULT);
        assertEquals(Arrays.asList(
                "mouse:" + MouseButtonPacket.BUTTON_RIGHT + ":down",
                "mouse:" + MouseButtonPacket.BUTTON_RIGHT + ":up"), events);
        events.clear();

        // Native pen path with default mapping suppresses duplicate KEYCODE_STYLUS_BUTTON_PRIMARY mouse clicks.
        mapper.noteNativePenMotionButton(StylusButtonMapper.Button.PRIMARY, true);
        mapper.onKeyButton(StylusButtonMapper.Button.PRIMARY, true, StylusButtonMapper.VALUE_DEFAULT);
        mapper.onKeyButton(StylusButtonMapper.Button.PRIMARY, false, StylusButtonMapper.VALUE_DEFAULT);
        mapper.noteNativePenMotionButton(StylusButtonMapper.Button.PRIMARY, false);
        assertTrue("Native pen button must not also synthesize a mouse right-click", events.isEmpty());

        // Custom Undo chord, holdable Shift modifier, and Control Center action.
        mapper.onKeyButton(StylusButtonMapper.Button.PRIMARY, true, StylusButtonMapper.VALUE_KEY_CTRL_Z);
        mapper.onKeyButton(StylusButtonMapper.Button.PRIMARY, false, StylusButtonMapper.VALUE_KEY_CTRL_Z);
        mapper.onKeyButton(StylusButtonMapper.Button.SECONDARY, true, StylusButtonMapper.VALUE_KEY_SHIFT);
        mapper.onKeyButton(StylusButtonMapper.Button.TAIL, true, StylusButtonMapper.VALUE_CONTROL_CENTER);
        mapper.onKeyButton(StylusButtonMapper.Button.TAIL, false, StylusButtonMapper.VALUE_CONTROL_CENTER);
        mapper.releaseAll();

        assertEquals(Arrays.asList(
                "shortcut:[" + KeyEvent.KEYCODE_CTRL_LEFT + ", " + KeyEvent.KEYCODE_Z + "]",
                "key:" + KeyEvent.KEYCODE_SHIFT_LEFT + ":down",
                "control_center",
                "key:" + KeyEvent.KEYCODE_SHIFT_LEFT + ":up"), events);
    }

    @Test
    public void gameKeyboardInputInterceptsStylusKeycodes308To311() {
        RecordingConn conn = new RecordingConn();
        Game game = createGame(conn);
        PreferenceConfiguration prefs = ReflectionHelpers.getField(game, "prefConfig");
        prefs.stylusButtonPrimary = StylusButtonMapper.VALUE_MOUSE_RIGHT;
        prefs.stylusButtonSecondary = StylusButtonMapper.VALUE_KEY_SPACE;
        prefs.stylusButtonTertiary = StylusButtonMapper.VALUE_DEFAULT; // Mouse Back (X1)
        prefs.stylusButtonTail = StylusButtonMapper.VALUE_MOUSE_X2;

        // Primary (308) with repeat swallowed
        assertTrue(game.handleKeyDown(stylusKey(308, KeyEvent.ACTION_DOWN, 0)));
        assertTrue(game.handleKeyDown(stylusKey(308, KeyEvent.ACTION_DOWN, 1)));
        assertTrue(game.handleKeyUp(stylusKey(308, KeyEvent.ACTION_UP, 0)));

        // Secondary (309) hold Space
        assertTrue(game.handleKeyDown(stylusKey(309, KeyEvent.ACTION_DOWN, 0)));
        assertTrue(game.handleKeyUp(stylusKey(309, KeyEvent.ACTION_UP, 0)));

        // Tertiary (310) default -> X1, Tail (311) -> X2
        assertTrue(game.handleKeyDown(stylusKey(310, KeyEvent.ACTION_DOWN, 0)));
        assertTrue(game.handleKeyUp(stylusKey(310, KeyEvent.ACTION_UP, 0)));
        assertTrue(game.handleKeyDown(stylusKey(311, KeyEvent.ACTION_DOWN, 0)));
        assertTrue(game.handleKeyUp(stylusKey(311, KeyEvent.ACTION_UP, 0)));

        assertEquals(Arrays.asList(
                MouseButtonPacket.BUTTON_RIGHT + ":down",
                MouseButtonPacket.BUTTON_RIGHT + ":up",
                MouseButtonPacket.BUTTON_X1 + ":down",
                MouseButtonPacket.BUTTON_X1 + ":up",
                MouseButtonPacket.BUTTON_X2 + ":down",
                MouseButtonPacket.BUTTON_X2 + ":up"), conn.mouseButtons);
        short vkSpace = KeyboardTranslator.translateKeyCode(KeyEvent.KEYCODE_SPACE);
        assertEquals(Arrays.asList(vkSpace + ":down", vkSpace + ":up"), conn.keys);
    }

    @Test
    public void stylusKeyUpClearsHeldStateEvenWhenMenuOpensCaptureDropsOrDisconnected() {
        RecordingConn conn = new RecordingConn();
        Game game = createGame(conn);
        PreferenceConfiguration prefs = ReflectionHelpers.getField(game, "prefConfig");
        prefs.stylusButtonPrimary = StylusButtonMapper.VALUE_MOUSE_RIGHT;
        prefs.stylusButtonSecondary = StylusButtonMapper.VALUE_KEY_SHIFT;

        // Press primary -> streamMenu opens before key up -> key up must still clear keyHeld[] & release button.
        assertTrue(game.handleKeyDown(stylusKey(308, KeyEvent.ACTION_DOWN, 0)));
        assertTrue(game.stylusButtons.hasHeldMouseButton());
        ReflectionHelpers.setField(game, "streamMenu", new Dialog(game));
        assertFalse(game.handleKeyUp(stylusKey(308, KeyEvent.ACTION_UP, 0)));
        assertFalse("Mouse button must be released even if streamMenu is open on key up",
                game.stylusButtons.hasHeldMouseButton());
        ReflectionHelpers.setField(game, "streamMenu", null);

        // Next press of primary must fire again (proving keyHeld[] was not left stuck true).
        conn.mouseButtons.clear();
        assertTrue(game.handleKeyDown(stylusKey(308, KeyEvent.ACTION_DOWN, 0)));
        assertTrue(game.handleKeyUp(stylusKey(308, KeyEvent.ACTION_UP, 0)));
        assertEquals(Arrays.asList(
                MouseButtonPacket.BUTTON_RIGHT + ":down",
                MouseButtonPacket.BUTTON_RIGHT + ":up"), conn.mouseButtons);

        // Press secondary -> grab drops & stream disconnects before key up -> key up must clear keyHeld[].
        assertTrue(game.handleKeyDown(stylusKey(309, KeyEvent.ACTION_DOWN, 0)));
        ReflectionHelpers.setField(game, "grabbedInput", false);
        ReflectionHelpers.setField(game, "connected", false);
        assertFalse(game.handleKeyUp(stylusKey(309, KeyEvent.ACTION_UP, 0)));

        // Reconnect and re-grab: pressing secondary again must send KEY_DOWN cleanly.
        conn.keys.clear();
        ReflectionHelpers.setField(game, "grabbedInput", true);
        ReflectionHelpers.setField(game, "connected", true);
        assertTrue(game.handleKeyDown(stylusKey(309, KeyEvent.ACTION_DOWN, 0)));
        assertTrue(game.handleKeyUp(stylusKey(309, KeyEvent.ACTION_UP, 0)));
        short vkShift = KeyboardTranslator.translateKeyCode(KeyEvent.KEYCODE_SHIFT_LEFT);
        assertEquals(Arrays.asList(vkShift + ":down", vkShift + ":up"), conn.keys);
    }

    @Test
    public void stylusReleaseAndLifecycleClearCustomPressedKeysEvenWhenCannotSendInput() {
        RecordingConn conn = new RecordingConn();
        Game game = createGame(conn);
        PreferenceConfiguration prefs = ReflectionHelpers.getField(game, "prefConfig");
        prefs.stylusButtonSecondary = StylusButtonMapper.VALUE_KEY_SHIFT;
        prefs.stylusButtonPrimary = StylusButtonMapper.VALUE_MOUSE_RIGHT;

        // Hold Shift via stylus button, then lose input permission before releasing.
        assertTrue(game.handleKeyDown(stylusKey(309, KeyEvent.ACTION_DOWN, 0)));
        java.util.Map<Short, Integer> customPressed = ReflectionHelpers.getField(game.keyboardInput, "customPressedKeys");
        assertEquals(1, customPressed.size());

        conn.allowInput = false;
        game.keyboardInput.releaseKeyboardInput();
        assertTrue("customPressedKeys must be cleared even when !conn.canSendInput()", customPressed.isEmpty());

        // Also verify sendCustomKey(..., false) directly removes keys when !conn.canSendInput().
        conn.allowInput = true;
        game.keyboardInput.sendCustomKey(KeyEvent.KEYCODE_CTRL_LEFT, true);
        assertEquals(1, customPressed.size());
        conn.allowInput = false;
        game.keyboardInput.sendCustomKey(KeyEvent.KEYCODE_CTRL_LEFT, false);
        assertTrue("sendCustomKey(false) must remove key even when !conn.canSendInput()", customPressed.isEmpty());

        // Verify GameLifecycle.onPause() and GameConnection.stopConnection() release held stylus buttons.
        conn.allowInput = true;
        conn.mouseButtons.clear();
        assertTrue(game.handleKeyDown(stylusKey(308, KeyEvent.ACTION_DOWN, 0)));
        assertTrue(game.stylusButtons.hasHeldMouseButton());
        GameLifecycle lifecycle = ReflectionHelpers.getField(game, "lifecycle");
        lifecycle.onPause();
        assertFalse("onPause must release held stylus buttons", game.stylusButtons.hasHeldMouseButton());
        assertEquals(Arrays.asList(
                MouseButtonPacket.BUTTON_RIGHT + ":down",
                MouseButtonPacket.BUTTON_RIGHT + ":up"), conn.mouseButtons);

        conn.mouseButtons.clear();
        ReflectionHelpers.setField(game, "connected", false);
        ReflectionHelpers.setField(game, "connecting", false);
        game.stylusButtons.onKeyButton(StylusButtonMapper.Button.PRIMARY, true, StylusButtonMapper.VALUE_MOUSE_RIGHT);
        assertTrue(game.stylusButtons.hasHeldMouseButton());
        ReflectionHelpers.setField(game, "tombstonePrefs", game.getSharedPreferences("tombstone_test", 0));
        game.streamConnection.stopConnection();
        assertFalse("stopConnection must release held stylus buttons", game.stylusButtons.hasHeldMouseButton());
        assertEquals(Arrays.asList(
                MouseButtonPacket.BUTTON_RIGHT + ":down",
                MouseButtonPacket.BUTTON_RIGHT + ":up"), conn.mouseButtons);
    }

    private static KeyEvent stylusKey(int keyCode, int action, int repeat) {
        return new KeyEvent(0, 10, action, keyCode, repeat, 0, -1, 0, 0, InputDevice.SOURCE_STYLUS);
    }

    private static Game createGame(RecordingConn connection) {
        Game game = Robolectric.buildActivity(Game.class).get();
        ReflectionHelpers.setField(game, "conn", connection);
        ReflectionHelpers.setField(game, "prefConfig", new PreferenceConfiguration());
        ReflectionHelpers.setField(game, "keyboardTranslator", new KeyboardTranslator());
        ReflectionHelpers.setField(game, "inputCaptureProvider", new InputCaptureProvider() {});
        ReflectionHelpers.setField(game, "grabbedInput", true);
        ReflectionHelpers.setField(game, "connected", true);
        return game;
    }

    private static final class RecordingConn extends NvConnection {
        final List<String> keys = new ArrayList<>();
        final List<String> mouseButtons = new ArrayList<>();
        boolean allowInput = true;

        RecordingConn() {
            super(null, new ComputerDetails.AddressTuple("127.0.0.1", 47989), 47984, "test",
                    new StreamConfiguration.Builder().build(), null, null);
        }

        @Override public boolean canSendInput() { return allowInput; }

        @Override public void sendKeyboardInput(short keyMap, byte keyDirection, byte modifier, byte flags) {
            keys.add(keyMap + ":" + (keyDirection == KeyboardPacket.KEY_DOWN ? "down" : "up"));
        }

        @Override public void sendMouseButtonDown(byte button) {
            mouseButtons.add(button + ":down");
        }

        @Override public void sendMouseButtonUp(byte button) {
            mouseButtons.add(button + ":up");
        }
    }
}
