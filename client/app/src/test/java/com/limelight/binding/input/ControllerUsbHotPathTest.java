/**
 * Verifies the USB/gamepad hot path avoids redundant JNI crossings for markSlotHasInput and
 * releaseQuitComboStep and reuses the stick deadzone output buffer without per-call allocation.
 */
package com.limelight.binding.input;

import android.app.Activity;
import android.app.Application;

import com.limelight.binding.input.driver.AbstractController;
import com.limelight.nvstream.NvConnection;
import com.limelight.nvstream.StreamConfiguration;
import com.limelight.nvstream.http.ComputerDetails;
import com.limelight.nvstream.input.ControllerPacket;
import com.limelight.nvstream.jni.MoonBridge;
import com.limelight.nvstream.jni.NightjarInputJni;
import com.limelight.preferences.PreferenceConfiguration;
import com.limelight.utils.Vector2d;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.annotation.Config;
import org.robolectric.util.ReflectionHelpers;

import java.util.Map;
import java.util.concurrent.atomic.AtomicIntegerArray;

import static org.junit.Assert.*;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 29, application = Application.class,
        shadows = com.limelight.PcViewLifecycleTest.NoNativeMoonBridge.class,
        instrumentedPackages = "com.limelight.nvstream.jni")
public class ControllerUsbHotPathTest {

    @Test
    public void repeatedUsbReportsMarkSlotOnceAndSkipReleaseQuitComboUntilArmed() {
        try (ActivityController<Activity> activity = Robolectric.buildActivity(Activity.class).create()) {
            Connection connection = new Connection();
            PreferenceConfiguration prefs = new PreferenceConfiguration();
            prefs.multiController = true;
            ControllerHandler handler = new ControllerHandler(activity.get(), connection, null, prefs);
            Pad pad = new Pad();
            long freshSlotState = 0L;
            long originalSlotState = 0L;
            try {
                handler.deviceAdded(pad);
                AtomicIntegerArray slotsWithInput = ReflectionHelpers.getField(handler, "controllerSlotsWithInput");
                assertEquals("slot 0 initially unmarked", 0, slotsWithInput.get(0));
                assertFalse("Rust slot state initially unmarked",
                        NightjarInputJni.slotHasInput(handler.slotStateHandle, (short) 0));

                // First USB report marks slot 0 in both Java guard and Rust SlotState.
                handler.reportControllerState(42, ControllerPacket.A_FLAG, 0.25f, -0.25f, 0f, 0f, 0f, 0f);
                assertEquals(1, connection.inputs);
                assertEquals("slot 0 marked in Java guard", 1, slotsWithInput.get(0));
                assertTrue("slot 0 marked in Rust SlotState on first report",
                        NightjarInputJni.slotHasInput(handler.slotStateHandle, (short) 0));

                // Swap in a fresh Rust SlotState with slot 0 active (reserved) but has_input=false.
                // Because Java's controllerSlotsWithInput already marked slot 0, 100 more HID reports
                // must NOT cross JNI to call markSlotHasInput again.
                originalSlotState = handler.slotStateHandle;
                freshSlotState = NightjarInputJni.slotStateCreate((short) 0, false, false, false);
                assertEquals(0, NightjarInputJni.assignUsbDeviceSlot(freshSlotState, true) & 0xFF);
                assertFalse(NightjarInputJni.slotHasInput(freshSlotState, (short) 0));
                ReflectionHelpers.setField(handler, "slotStateHandle", freshSlotState);

                for (int i = 0; i < 100; i++) {
                    handler.reportControllerState(42, (i & 1) == 0 ? ControllerPacket.A_FLAG : 0,
                            0.25f, -0.25f, 0f, 0f, 0f, 0f);
                }
                assertEquals("all 100 subsequent USB HID reports were delivered", 101, connection.inputs);
                assertFalse("markSlotHasInput was NOT called again after slot 0 was already marked",
                        NightjarInputJni.slotHasInput(freshSlotState, (short) 0));

                // With quitComboPending == false, releasing all buttons skips releaseQuitComboStep.
                Map<Integer, ControllerHandler.UsbDeviceContext> usbContexts =
                        ReflectionHelpers.getField(handler, "usbDeviceContexts");
                ControllerHandler.UsbDeviceContext ctx = usbContexts.get(42);
                assertNotNull(ctx);
                assertFalse(ctx.quitComboPending);
                handler.buttons.releaseQuitCombo(ctx, 0);
                assertFalse(ctx.quitComboPending);

                // Arming quitComboPending keeps it pending while buttons are still held, then triggers
                // releaseQuitComboStep and clears quitComboPending once buttons are released.
                ctx.quitComboPending = true;
                handler.reportControllerState(42, ControllerPacket.A_FLAG, 0f, 0f, 0f, 0f, 0f, 0f);
                assertTrue("quit combo stays pending while buttons remain held", ctx.quitComboPending);

                handler.reportControllerState(42, 0, 0f, 0f, 0f, 0f, 0f, 0f);
                assertFalse("quitComboPending cleared after buttons released", ctx.quitComboPending);
            } finally {
                if (originalSlotState != 0L) {
                    ReflectionHelpers.setField(handler, "slotStateHandle", originalSlotState);
                }
                if (freshSlotState != 0L) {
                    NightjarInputJni.slotStateDestroy(freshSlotState);
                }
                handler.destroy();
            }
        }
    }

    @Test
    public void applyStickDeadzoneReusesThreadLocalBufferWithoutAllocation() {
        ThreadLocal<float[]> scratch = ReflectionHelpers.getStaticField(ControllerHandler.class, "STICK_DEADZONE_OUT");
        Vector2d v = new Vector2d();
        v.initialize(0.5f, 0.0f);
        ControllerHandler.applyStickDeadzone(v, 0.1f);
        float[] first = scratch.get();
        assertEquals(0.5f, v.getX(), 1e-5f);
        assertEquals(0.0f, v.getY(), 1e-5f);

        v.initialize(0.0f, 0.05f);
        ControllerHandler.applyStickDeadzone(v, 0.1f);
        assertSame("reuses per-thread float[2] buffer", first, scratch.get());
        assertEquals(0.0f, v.getX(), 1e-5f);
        assertEquals(0.0f, v.getY(), 1e-5f);

        v.initialize(0.8f, 0.0f);
        ControllerHandler.applyStickDeadzone(v, 0.1f, 0.0f);
        assertSame("range overload reuses per-thread float[2] buffer", first, scratch.get());
        assertTrue(v.getX() > 0.75f);
    }

    private static class Connection extends NvConnection {
        int inputs;

        Connection() {
            super(null, new ComputerDetails.AddressTuple("127.0.0.1", 47989), 47984, "test",
                    new StreamConfiguration.Builder().build(), null, null);
        }

        @Override
        public boolean canSendInput() {
            return true;
        }

        @Override
        public boolean canSendControllerInput() {
            return true;
        }

        @Override
        public int sendControllerArrivalEvent(byte slot, short activeMask, byte type, int buttons, short capabilities) {
            return 0;
        }

        @Override
        public void sendControllerInput(short slot, short mask, int buttons, byte leftTrigger,
                                        byte rightTrigger, short leftX, short leftY, short rightX, short rightY) {
            inputs++;
        }
    }

    private static class Pad extends AbstractController {
        Pad() {
            super(42, null, 0x054c, 0x0ce6);
            type = MoonBridge.LI_CTYPE_PS;
            capabilities = (short) (MoonBridge.LI_CCAP_HAPTICS_PCM | MoonBridge.LI_CCAP_RUMBLE);
        }

        @Override public boolean start() { return true; }
        @Override public void stop() { }
        @Override public void rumble(short low, short high) { }
        @Override public void rumbleTriggers(short left, short right) { }
    }
}
