/**
 * Direct Android {@link android.hardware.usb.UsbManager} HID driver for the physical Steam
 * Controller (2026) over USB ({@code 28de:1302}) and its wireless puck ({@code 28de:1304}).
 *
 * <p>Claims the vendor HID interface, disables lizard mode, reads hardware firmware attributes
 * ({@code 0x5500_0008}) for host {@code vhf_steam} parity on connect and reconnect, decodes
 * {@code 0x42} input and {@code 0x43} battery reports (buttons, triggers, sticks, dual capacitive
 * trackpads, grip/stick touch, accel/gyro), and routes host {@code 0x5504} ({@code SteamHaptic})
 * and {@code 0x5505} ({@code SteamSettings}) directly back to hardware.
 *
 * <p>Report layouts, button masks, IMU scaling, and feature commands follow Valve's Steam
 * Controller (2026) HID protocol as captured in {@code Nonary/libvirtualgamepad}
 * ({@code include/libvirtualgamepad/sc26_usb.h}, MIT) and {@code Nonary/Vibepollo}
 * ({@code src/steam_controller_protocol.h}, GPL-3.0).
 */
package com.limelight.binding.input.driver;

import android.hardware.usb.UsbConstants;
import android.hardware.usb.UsbDevice;
import android.hardware.usb.UsbDeviceConnection;
import android.hardware.usb.UsbEndpoint;
import android.hardware.usb.UsbInterface;

import com.limelight.LimeLog;
import com.limelight.nvstream.input.ControllerPacket;
import com.limelight.nvstream.jni.MoonBridge;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

public class SteamController2026Driver extends AbstractController {
    public static final int VALVE_VENDOR_ID = 0x28DE;
    public static final int PRODUCT_ID_USB = 0x1302;
    public static final int PRODUCT_ID_PUCK = 0x1304;

    // Arrival capabilities scoped to LI_CTYPE_STEAM (0x04).
    public static final short LI_CCAP_GRIP_SENSE = 0x0200;
    public static final short LI_CCAP_STICK_TOUCH = 0x0400;
    public static final short LI_CCAP_STEAM_HAPTIC = 0x0800;
    public static final short LI_CCAP_SC26_BUTTONS = 0x1000;
    public static final short LI_CCAP_STEAM_SETTINGS = 0x2000;
    /** 0x4000 on LI_CTYPE_STEAM (0x04); strictly distinct from PlayStation speaker 0x4000 on type 0x02. */
    public static final short LI_CCAP_STEAM_ATTRIBUTES = 0x4000;

    // Upper Moonlight button flags above MISC_FLAG (0x0020_0000).
    /** Shares 0x0040_0000 with Switch 2 Pro's C button; isolated by controller type / capability. */
    public static final int LEFT_GRIP_TOUCH_FLAG = 0x0040_0000;
    public static final int RIGHT_GRIP_TOUCH_FLAG = 0x0080_0000;
    public static final int LEFT_STICK_TOUCH_FLAG = 0x0100_0000;
    public static final int RIGHT_STICK_TOUCH_FLAG = 0x0200_0000;
    public static final int LEFT_PAD_CLICK_FLAG = 0x0400_0000;
    public static final int RIGHT_PAD_CLICK_FLAG = 0x0800_0000;
    public static final int LEFT_TRIGGER_CLICK_FLAG = 0x1000_0000;
    public static final int RIGHT_TRIGGER_CLICK_FLAG = 0x2000_0000;
    /** Switch 2 Pro C-button wire bit (identical numeric bit to LEFT_GRIP_TOUCH_FLAG). */
    public static final int SWITCH2_C_BUTTON_FLAG = 0x0040_0000;

    // Raw SC26 HID input report (0x42) button bitmask.
    public static final int SC26_BTN_A = 0x0000_0001;
    public static final int SC26_BTN_B = 0x0000_0002;
    public static final int SC26_BTN_X = 0x0000_0004;
    public static final int SC26_BTN_Y = 0x0000_0008;
    public static final int SC26_BTN_QAM = 0x0000_0010;
    public static final int SC26_BTN_R3 = 0x0000_0020;
    public static final int SC26_BTN_VIEW = 0x0000_0040;
    public static final int SC26_BTN_R4 = 0x0000_0080;
    public static final int SC26_BTN_R5 = 0x0000_0100;
    public static final int SC26_BTN_R = 0x0000_0200;
    public static final int SC26_BTN_DPAD_DOWN = 0x0000_0400;
    public static final int SC26_BTN_DPAD_RIGHT = 0x0000_0800;
    public static final int SC26_BTN_DPAD_LEFT = 0x0000_1000;
    public static final int SC26_BTN_DPAD_UP = 0x0000_2000;
    public static final int SC26_BTN_MENU = 0x0000_4000;
    public static final int SC26_BTN_L3 = 0x0000_8000;
    public static final int SC26_BTN_STEAM = 0x0001_0000;
    public static final int SC26_BTN_L4 = 0x0002_0000;
    public static final int SC26_BTN_L5 = 0x0004_0000;
    public static final int SC26_BTN_L = 0x0008_0000;
    public static final int SC26_BTN_RIGHT_STICK_TOUCH = 0x0010_0000;
    public static final int SC26_BTN_RIGHT_PAD_TOUCH = 0x0020_0000;
    public static final int SC26_BTN_RIGHT_PAD_CLICK = 0x0040_0000;
    public static final int SC26_BTN_RIGHT_TRIGGER_CLICK = 0x0080_0000;
    public static final int SC26_BTN_LEFT_STICK_TOUCH = 0x0100_0000;
    public static final int SC26_BTN_LEFT_PAD_TOUCH = 0x0200_0000;
    public static final int SC26_BTN_LEFT_PAD_CLICK = 0x0400_0000;
    public static final int SC26_BTN_LEFT_TRIGGER_CLICK = 0x0800_0000;
    public static final int SC26_BTN_RIGHT_GRIP_TOUCH = 0x1000_0000;
    public static final int SC26_BTN_LEFT_GRIP_TOUCH = 0x2000_0000;

    // HID report IDs, sizes, and feature commands.
    public static final byte FEATURES_REPORT_ID = 0x01;
    public static final int FEATURE_REPORT_SIZE = 64;
    public static final byte INPUT_REPORT_ID = 0x42;
    public static final int INPUT_REPORT_SIZE = 54;
    public static final byte BATTERY_REPORT_ID = 0x43;
    public static final int BATTERY_REPORT_SIZE = 15;

    public static final byte CMD_CLEAR_DIGITAL_MAPPINGS = (byte) 0x81;
    public static final byte CMD_GET_ATTRIBUTES_VALUES = (byte) 0x83;
    public static final byte CMD_SET_SETTINGS_VALUES = (byte) 0x87;
    public static final byte CMD_LOAD_DEFAULT_SETTINGS = (byte) 0x8E;
    public static final byte CMD_GET_STRING_ATTRIBUTE = (byte) 0xAE;
    public static final byte CMD_GET_DEVICE_INFO = (byte) 0xF2;

    public static final byte ATTR_CAPABILITIES = 2;
    public static final byte ATTR_FIRMWARE_BUILD_TIME = 4;
    public static final byte ATTR_BOARD_REVISION = 9;
    public static final byte ATTR_BOOTLOADER_BUILD_TIME = 10;

    public static final byte STRING_ATTR_BOARD_SERIAL = 0x00;
    public static final byte STRING_ATTR_UNIT_SERIAL = 0x01;

    public static final byte SETTING_LIZARD_MODE = 9;
    public static final byte SETTING_IMU_MODE = 48;
    public static final int IMU_MODE_GYRO_ACCEL = 0x0018;

    public static final int STEAM_ATTRIBUTES_MAGIC = 0x5500_0008;
    public static final int STEAM_ATTRIBUTES_BYTES = 84;
    public static final byte LI_SCATTR_FIRMWARE_BUILD_TIME = 0x01;
    public static final byte LI_SCATTR_BOOTLOADER_BUILD_TIME = 0x02;
    public static final byte LI_SCATTR_BOARD_REVISION = 0x04;
    public static final byte LI_SCATTR_CAPABILITIES = 0x08;
    public static final byte LI_SCATTR_BUILD_ID = 0x40;
    public static final byte LI_SCATTR_SERIALS = (byte) 0x80;
    public static final byte LI_SCATTR_TRANSPORT_USB = 0;
    public static final byte LI_SCATTR_TRANSPORT_PUCK = 2;

    public static final short FULL_CAPABILITIES = (short) (
            MoonBridge.LI_CCAP_ANALOG_TRIGGERS
                    | MoonBridge.LI_CCAP_RUMBLE
                    | MoonBridge.LI_CCAP_TOUCHPAD
                    | MoonBridge.LI_CCAP_DUAL_TOUCHPAD
                    | MoonBridge.LI_CCAP_ACCEL
                    | MoonBridge.LI_CCAP_GYRO
                    | MoonBridge.LI_CCAP_BATTERY_STATE
                    | LI_CCAP_GRIP_SENSE
                    | LI_CCAP_STICK_TOUCH
                    | LI_CCAP_STEAM_HAPTIC
                    | LI_CCAP_SC26_BUTTONS
                    | LI_CCAP_STEAM_SETTINGS
                    | LI_CCAP_STEAM_ATTRIBUTES
    );

    public static final int SUPPORTED_BUTTONS =
            ControllerPacket.A_FLAG | ControllerPacket.B_FLAG
                    | ControllerPacket.X_FLAG | ControllerPacket.Y_FLAG
                    | ControllerPacket.UP_FLAG | ControllerPacket.DOWN_FLAG
                    | ControllerPacket.LEFT_FLAG | ControllerPacket.RIGHT_FLAG
                    | ControllerPacket.PLAY_FLAG | ControllerPacket.BACK_FLAG
                    | ControllerPacket.LS_CLK_FLAG | ControllerPacket.RS_CLK_FLAG
                    | ControllerPacket.LB_FLAG | ControllerPacket.RB_FLAG
                    | ControllerPacket.SPECIAL_BUTTON_FLAG | ControllerPacket.MISC_FLAG
                    | ControllerPacket.PADDLE1_FLAG | ControllerPacket.PADDLE2_FLAG
                    | ControllerPacket.PADDLE3_FLAG | ControllerPacket.PADDLE4_FLAG
                    | LEFT_GRIP_TOUCH_FLAG | RIGHT_GRIP_TOUCH_FLAG
                    | LEFT_STICK_TOUCH_FLAG | RIGHT_STICK_TOUCH_FLAG
                    | LEFT_PAD_CLICK_FLAG | RIGHT_PAD_CLICK_FLAG
                    | LEFT_TRIGGER_CLICK_FLAG | RIGHT_TRIGGER_CLICK_FLAG;

    private static final int HID_REQ_GET_REPORT = 0x01;
    private static final int HID_REQ_SET_REPORT = 0x09;
    private static final int HID_RT_OUTPUT = 0x0200;
    private static final int HID_RT_FEATURE = 0x0300;
    private static final int USB_REQ_TYPE_CLASS_IF_OUT = 0x21;
    private static final int USB_REQ_TYPE_CLASS_IF_IN = 0xA1;
    private static final int USB_TIMEOUT_MS = 1000;
    private static final int READ_TIMEOUT_MS = 100;

    private static final float ACCEL_SCALE = 9.807f / 16384.0f;
    private static final float GYRO_SCALE = 1000.0f / 16384.0f;

    private final UsbDevice device;
    private final UsbDeviceConnection connection;
    private final Object usbWriteLock = new Object();

    private UsbInterface hidInterface;
    private UsbEndpoint inEndpoint;
    private UsbEndpoint outEndpoint;
    private Thread inputThread;
    private volatile boolean stopped;
    private volatile boolean stopQueued;
    private volatile boolean added;
    private volatile boolean accelEnabled;
    private volatile boolean gyroEnabled;
    private boolean imuActive;

    private final boolean[] padActive = new boolean[2];
    private final float[] lastPadX = new float[2];
    private final float[] lastPadY = new float[2];
    private final float[] lastPadP = new float[2];
    private byte lastBatteryState = MoonBridge.LI_BATTERY_STATE_UNKNOWN;
    private byte lastBatteryPercent = MoonBridge.LI_BATTERY_PERCENTAGE_UNKNOWN;

    private byte[] cachedAttributes;

    public SteamController2026Driver(UsbDevice device, UsbDeviceConnection connection,
                                     int deviceId, UsbDriverListener listener) {
        super(deviceId, listener, device.getVendorId(), device.getProductId(), device.getDeviceName());
        this.device = device;
        this.connection = connection;
        this.type = MoonBridge.LI_CTYPE_STEAM;
        this.capabilities = FULL_CAPABILITIES;
        this.supportedButtonFlags = SUPPORTED_BUTTONS;
    }

    public int getUsbDeviceId() {
        return device.getDeviceId();
    }

    public static boolean isSc26Device(int vendorId, int productId) {
        return vendorId == VALVE_VENDOR_ID
                && (productId == PRODUCT_ID_USB || productId == PRODUCT_ID_PUCK);
    }

    public static byte transportForProductId(int productId) {
        return productId == PRODUCT_ID_PUCK ? LI_SCATTR_TRANSPORT_PUCK : LI_SCATTR_TRANSPORT_USB;
    }

    public static boolean canClaimDevice(UsbDevice device) {
        return device != null
                && isSc26Device(device.getVendorId(), device.getProductId())
                && findHidInterface(device) != null;
    }

    static UsbInterface findHidInterface(UsbDevice device) {
        UsbInterface fallback = null;
        for (int i = 0; i < device.getInterfaceCount(); i++) {
            UsbInterface iface = device.getInterface(i);
            if (iface.getInterfaceClass() != UsbConstants.USB_CLASS_HID) {
                continue;
            }
            boolean hasIn = false;
            for (int e = 0; e < iface.getEndpointCount(); e++) {
                UsbEndpoint ep = iface.getEndpoint(e);
                if (ep.getType() == UsbConstants.USB_ENDPOINT_XFER_INT
                        && ep.getDirection() == UsbConstants.USB_DIR_IN) {
                    hasIn = true;
                    break;
                }
            }
            if (!hasIn) {
                continue;
            }
            // Prefer non-boot vendor HID collection over boot mouse/keyboard interfaces.
            boolean isBootHid = iface.getInterfaceSubclass() == 1
                    && (iface.getInterfaceProtocol() == 1 || iface.getInterfaceProtocol() == 2);
            if (!isBootHid) {
                return iface;
            }
            if (fallback == null) {
                fallback = iface;
            }
        }
        return fallback;
    }

    /**
     * Enforces {@code 0x0040_0000} isolation between Switch 2 Pro's C button and SC26's left
     * grip touch ({@link #LEFT_GRIP_TOUCH_FLAG}).
     */
    public static int filterButtonFlags(byte controllerType, short capabilities, int buttons,
                                        boolean hostSupportsControllerIdentity) {
        if (controllerType == MoonBridge.LI_CTYPE_STEAM
                || (capabilities & LI_CCAP_GRIP_SENSE) != 0) {
            return buttons;
        }
        if (controllerType == MoonBridge.LI_CTYPE_NINTENDO && hostSupportsControllerIdentity) {
            return buttons;
        }
        return buttons & ~SWITCH2_C_BUTTON_FLAG;
    }

    /**
     * Enforces {@code 0x4000} capability scoping: {@link #LI_CCAP_STEAM_ATTRIBUTES} on
     * {@link MoonBridge#LI_CTYPE_STEAM} vs PlayStation speaker on {@link MoonBridge#LI_CTYPE_PS}.
     */
    public static short scopeCapabilities(byte controllerType, short capabilities) {
        if (controllerType == MoonBridge.LI_CTYPE_STEAM) {
            return capabilities;
        }
        if (controllerType == MoonBridge.LI_CTYPE_PS) {
            return (short) (capabilities & ~(LI_CCAP_STEAM_HAPTIC | LI_CCAP_STEAM_SETTINGS));
        }
        return (short) (capabilities & ~(LI_CCAP_STEAM_ATTRIBUTES | LI_CCAP_STEAM_HAPTIC | LI_CCAP_STEAM_SETTINGS));
    }

    /** Maps raw SC26 HID input report button bits into Moonlight 32-bit button flags. */
    public static int decodeButtons(int raw) {
        int out = 0;
        if ((raw & SC26_BTN_A) != 0) out |= ControllerPacket.A_FLAG;
        if ((raw & SC26_BTN_B) != 0) out |= ControllerPacket.B_FLAG;
        if ((raw & SC26_BTN_X) != 0) out |= ControllerPacket.X_FLAG;
        if ((raw & SC26_BTN_Y) != 0) out |= ControllerPacket.Y_FLAG;
        if ((raw & SC26_BTN_DPAD_UP) != 0) out |= ControllerPacket.UP_FLAG;
        if ((raw & SC26_BTN_DPAD_DOWN) != 0) out |= ControllerPacket.DOWN_FLAG;
        if ((raw & SC26_BTN_DPAD_LEFT) != 0) out |= ControllerPacket.LEFT_FLAG;
        if ((raw & SC26_BTN_DPAD_RIGHT) != 0) out |= ControllerPacket.RIGHT_FLAG;
        if ((raw & SC26_BTN_VIEW) != 0) out |= ControllerPacket.PLAY_FLAG;
        if ((raw & SC26_BTN_MENU) != 0) out |= ControllerPacket.BACK_FLAG;
        if ((raw & SC26_BTN_L3) != 0) out |= ControllerPacket.LS_CLK_FLAG;
        if ((raw & SC26_BTN_R3) != 0) out |= ControllerPacket.RS_CLK_FLAG;
        if ((raw & SC26_BTN_L) != 0) out |= ControllerPacket.LB_FLAG;
        if ((raw & SC26_BTN_R) != 0) out |= ControllerPacket.RB_FLAG;
        if ((raw & SC26_BTN_STEAM) != 0) out |= ControllerPacket.SPECIAL_BUTTON_FLAG;
        if ((raw & SC26_BTN_QAM) != 0) out |= ControllerPacket.MISC_FLAG;
        if ((raw & SC26_BTN_R4) != 0) out |= ControllerPacket.PADDLE1_FLAG;
        if ((raw & SC26_BTN_L4) != 0) out |= ControllerPacket.PADDLE2_FLAG;
        if ((raw & SC26_BTN_R5) != 0) out |= ControllerPacket.PADDLE3_FLAG;
        if ((raw & SC26_BTN_L5) != 0) out |= ControllerPacket.PADDLE4_FLAG;
        if ((raw & SC26_BTN_LEFT_GRIP_TOUCH) != 0) out |= LEFT_GRIP_TOUCH_FLAG;
        if ((raw & SC26_BTN_RIGHT_GRIP_TOUCH) != 0) out |= RIGHT_GRIP_TOUCH_FLAG;
        if ((raw & SC26_BTN_LEFT_STICK_TOUCH) != 0) out |= LEFT_STICK_TOUCH_FLAG;
        if ((raw & SC26_BTN_RIGHT_STICK_TOUCH) != 0) out |= RIGHT_STICK_TOUCH_FLAG;
        if ((raw & SC26_BTN_LEFT_PAD_CLICK) != 0) out |= LEFT_PAD_CLICK_FLAG;
        if ((raw & SC26_BTN_RIGHT_PAD_CLICK) != 0) out |= RIGHT_PAD_CLICK_FLAG;
        if ((raw & SC26_BTN_LEFT_TRIGGER_CLICK) != 0) out |= LEFT_TRIGGER_CLICK_FLAG;
        if ((raw & SC26_BTN_RIGHT_TRIGGER_CLICK) != 0) out |= RIGHT_TRIGGER_CLICK_FLAG;
        return out;
    }

    /** Expected HID output report byte length for an SC26 haptic report ID ({@code 0x80..=0x85}), or 0 if invalid. */
    public static int hapticReportSize(byte reportId) {
        switch (reportId & 0xFF) {
            case 0x80:
            case 0x83:
                return 10;
            case 0x81:
                return 8;
            case 0x82:
            case 0x85:
                return 4;
            case 0x84:
                return 9;
            default:
                return 0;
        }
    }

    /** Encodes a host {@code 0x5505} settings message into a 64-byte SC26 HID feature report ({@code 0x01}). */
    public static byte[] encodeSettingsFeatureReport(byte command, byte[] triples) {
        byte[] report = new byte[FEATURE_REPORT_SIZE];
        report[0] = FEATURES_REPORT_ID;
        report[1] = command;
        int len = triples == null ? 0 : triples.length;
        if (command == CMD_SET_SETTINGS_VALUES) {
            if (len % 3 != 0 || len > 27) {
                return null;
            }
            report[2] = (byte) len;
            if (len > 0) {
                System.arraycopy(triples, 0, report, 3, len);
            }
            return report;
        }
        if (command == CMD_LOAD_DEFAULT_SETTINGS && len == 0) {
            report[2] = 0;
            return report;
        }
        return null;
    }

    /** Builds a 64-byte SC26 HID feature request report ({@code 0x01}). */
    public static byte[] buildFeatureRequest(byte command, byte... payload) {
        byte[] out = new byte[FEATURE_REPORT_SIZE];
        out[0] = FEATURES_REPORT_ID;
        out[1] = command;
        int len = payload == null ? 0 : Math.min(payload.length, FEATURE_REPORT_SIZE - 3);
        out[2] = (byte) len;
        if (len > 0) {
            System.arraycopy(payload, 0, out, 3, len);
        }
        return out;
    }

    /** Assembles an 84-byte {@code 0x5500_0008} ({@code SteamAttributes}) packet from feature replies. */
    public static byte[] buildAttributesPacket(byte controllerNumber, byte transport,
                                               byte[] attrReply, byte[] devInfoReply,
                                               byte[] unitSerialReply, byte[] boardSerialReply) {
        int validMask = 0;
        int fwBuildTime = 0;
        int bootBuildTime = 0;
        int boardRevision = 0;
        int capWord = 0;
        byte[] buildId = new byte[16];
        byte[] unitSerial = new byte[16];
        byte[] boardSerial = new byte[16];

        if (attrReply != null && attrReply.length >= 3
                && attrReply[0] == FEATURES_REPORT_ID && attrReply[1] == CMD_GET_ATTRIBUTES_VALUES) {
            int len = Math.min(attrReply[2] & 0xFF, attrReply.length - 3);
            for (int off = 0; off + 5 <= len; off += 5) {
                byte tag = attrReply[3 + off];
                int val = readLeInt(attrReply, 4 + off);
                if (tag == ATTR_FIRMWARE_BUILD_TIME) {
                    fwBuildTime = val;
                    validMask |= LI_SCATTR_FIRMWARE_BUILD_TIME;
                } else if (tag == ATTR_BOOTLOADER_BUILD_TIME) {
                    bootBuildTime = val;
                    validMask |= LI_SCATTR_BOOTLOADER_BUILD_TIME;
                } else if (tag == ATTR_BOARD_REVISION) {
                    boardRevision = val;
                    validMask |= LI_SCATTR_BOARD_REVISION;
                } else if (tag == ATTR_CAPABILITIES) {
                    capWord = val;
                    validMask |= LI_SCATTR_CAPABILITIES;
                }
            }
        }

        if (devInfoReply != null && devInfoReply.length >= 44
                && devInfoReply[0] == FEATURES_REPORT_ID
                && devInfoReply[1] == CMD_GET_DEVICE_INFO
                && devInfoReply[3] == 0) {
            int fw = readLeInt(devInfoReply, 4);
            if (fw != 0) {
                fwBuildTime = fw;
                validMask |= LI_SCATTR_FIRMWARE_BUILD_TIME;
            }
            int rev = readLeInt(devInfoReply, 8);
            if (rev != 0) {
                boardRevision = rev;
                validMask |= LI_SCATTR_BOARD_REVISION;
            }
            if (copyPrintableAscii(buildId, devInfoReply, 12, 16)) {
                validMask |= LI_SCATTR_BUILD_ID;
            }
            if (copyPrintableAscii(unitSerial, devInfoReply, 28, 16)) {
                validMask |= LI_SCATTR_SERIALS;
            }
        }

        if (applyStringReply(unitSerialReply, STRING_ATTR_UNIT_SERIAL, unitSerial)) {
            validMask |= LI_SCATTR_SERIALS;
        }
        if (applyStringReply(boardSerialReply, STRING_ATTR_BOARD_SERIAL, boardSerial)) {
            validMask |= LI_SCATTR_SERIALS;
        }

        ByteBuffer buf = ByteBuffer.allocate(STEAM_ATTRIBUTES_BYTES);
        buf.order(ByteOrder.BIG_ENDIAN).putInt(STEAM_ATTRIBUTES_BYTES - 4);
        buf.order(ByteOrder.LITTLE_ENDIAN);
        buf.putInt(STEAM_ATTRIBUTES_MAGIC);
        buf.put(controllerNumber);
        buf.put(transport);
        buf.put((byte) validMask);
        buf.put((byte) 0);
        buf.putInt(fwBuildTime);
        buf.putInt(bootBuildTime);
        buf.putInt(boardRevision);
        buf.putInt(capWord);
        buf.putInt(0); // radio_firmware_build_time
        buf.putInt(0); // dongle_firmware_build_time
        buf.put(buildId);
        buf.put(unitSerial);
        buf.put(boardSerial);
        return buf.array();
    }

    private static boolean applyStringReply(byte[] reply, byte expectedTag, byte[] dst) {
        if (reply == null || reply.length < 5
                || reply[0] != FEATURES_REPORT_ID
                || reply[1] != CMD_GET_STRING_ATTRIBUTE
                || reply[3] != expectedTag) {
            return false;
        }
        int len = Math.min(reply[2] & 0xFF, reply.length - 3);
        return len >= 2 && copyPrintableAscii(dst, reply, 4, len - 1);
    }

    private static boolean copyPrintableAscii(byte[] dst, byte[] src, int offset, int maxLen) {
        int n = 0;
        int limit = Math.min(15, Math.min(maxLen, src.length - offset));
        for (int i = 0; i < dst.length; i++) dst[i] = 0;
        for (int i = 0; i < limit; i++) {
            int b = src[offset + i] & 0xFF;
            if (b == 0) break;
            if (b < 0x20 || b > 0x7E) {
                for (int j = 0; j < dst.length; j++) dst[j] = 0;
                return false;
            }
            dst[n++] = (byte) b;
        }
        return n > 0;
    }

    private static int readLeInt(byte[] b, int off) {
        return (b[off] & 0xFF)
                | ((b[off + 1] & 0xFF) << 8)
                | ((b[off + 2] & 0xFF) << 16)
                | ((b[off + 3] & 0xFF) << 24);
    }

    private static short readLeShort(byte[] b, int off) {
        return (short) ((b[off] & 0xFF) | ((b[off + 1] & 0xFF) << 8));
    }

    private static int readLeU16(byte[] b, int off) {
        return (b[off] & 0xFF) | ((b[off + 1] & 0xFF) << 8);
    }

    private static float clampUnit(float v) {
        return v < 0.0f ? 0.0f : (Math.min(v, 1.0f));
    }

    private static float stickToFloat(short raw) {
        return raw < 0 ? raw / 32768.0f : raw / 32767.0f;
    }

    private static float triggerToFloat(short raw) {
        return raw <= 0 ? 0.0f : clampUnit(raw / 32767.0f);
    }

    @Override
    public boolean start() {
        if (stopped) {
            return false;
        }
        hidInterface = findHidInterface(device);
        if (hidInterface == null) {
            LimeLog.warning("SteamController2026: no usable HID interface on " + device.getDeviceName());
            return false;
        }
        if (!connection.claimInterface(hidInterface, true)) {
            LimeLog.warning("SteamController2026: failed to claim HID interface on " + device.getDeviceName());
            return false;
        }
        for (int i = 0; i < hidInterface.getEndpointCount(); i++) {
            UsbEndpoint ep = hidInterface.getEndpoint(i);
            if (ep.getType() != UsbConstants.USB_ENDPOINT_XFER_INT) {
                continue;
            }
            if (ep.getDirection() == UsbConstants.USB_DIR_IN && inEndpoint == null) {
                inEndpoint = ep;
            } else if (ep.getDirection() == UsbConstants.USB_DIR_OUT && outEndpoint == null) {
                outEndpoint = ep;
            }
        }
        if (inEndpoint == null) {
            LimeLog.warning("SteamController2026: missing interrupt IN endpoint");
            return false;
        }

        // Disable lizard mode and capture firmware attributes before announcing controller arrival.
        sendFeatureReport(buildFeatureRequest(CMD_CLEAR_DIGITAL_MAPPINGS));
        sendFeatureReport(buildFeatureRequest(CMD_SET_SETTINGS_VALUES, SETTING_LIZARD_MODE, (byte) 0, (byte) 0));
        cachedAttributes = queryAttributes((byte) 0);

        if (stopped) {
            return false;
        }

        inputThread = new Thread(this::readLoop, "SC26-HID-" + getControllerId());
        inputThread.start();
        added = true;
        notifyDeviceAdded();
        return true;
    }

    @Override
    public void stop() {
        stopped = true;
        if (stopQueued) {
            return;
        }
        stopQueued = true;
        Thread reader = inputThread;
        if (reader != null) {
            reader.interrupt();
        }
        runOnUsbWorker(() -> {
            if (reader != null && reader != Thread.currentThread()) {
                try {
                    reader.join(500);
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                }
            }
            synchronized (usbWriteLock) {
                if (hidInterface != null) {
                    connection.releaseInterface(hidInterface);
                    hidInterface = null;
                }
                connection.close();
            }
            if (added) {
                added = false;
                notifyDeviceRemoved();
            }
        });
    }

    @Override
    public byte[] readSteamAttributesPacket(byte controllerNumber) {
        if (!stopped && hidInterface != null) {
            byte[] fresh = queryAttributes(controllerNumber);
            if (fresh != null) {
                cachedAttributes = fresh;
                return fresh;
            }
        }
        if (cachedAttributes == null) {
            return null;
        }
        byte[] copy = cachedAttributes.clone();
        copy[8] = controllerNumber;
        return copy;
    }

    private byte[] queryAttributes(byte controllerNumber) {
        byte[] attrReply = queryFeatureReply(buildFeatureRequest(CMD_GET_ATTRIBUTES_VALUES), CMD_GET_ATTRIBUTES_VALUES);
        byte[] devInfoReply = queryFeatureReply(buildFeatureRequest(CMD_GET_DEVICE_INFO, (byte) 0), CMD_GET_DEVICE_INFO);
        byte[] unitReply = queryFeatureReply(buildFeatureRequest(CMD_GET_STRING_ATTRIBUTE, STRING_ATTR_UNIT_SERIAL), CMD_GET_STRING_ATTRIBUTE);
        byte[] boardReply = queryFeatureReply(buildFeatureRequest(CMD_GET_STRING_ATTRIBUTE, STRING_ATTR_BOARD_SERIAL), CMD_GET_STRING_ATTRIBUTE);
        return buildAttributesPacket(
                controllerNumber,
                transportForProductId(getProductId()),
                attrReply,
                devInfoReply,
                unitReply,
                boardReply);
    }

    private byte[] queryFeatureReply(byte[] request, byte expectedCmd) {
        if (!sendFeatureReport(request)) {
            return null;
        }
        byte[] reply = new byte[FEATURE_REPORT_SIZE];
        for (int attempt = 0; attempt < 3 && !stopped; attempt++) {
            reply[0] = FEATURES_REPORT_ID;
            int n;
            synchronized (usbWriteLock) {
                if (stopped || hidInterface == null) return null;
                n = connection.controlTransfer(
                        USB_REQ_TYPE_CLASS_IF_IN,
                        HID_REQ_GET_REPORT,
                        HID_RT_FEATURE | (FEATURES_REPORT_ID & 0xFF),
                        hidInterface.getId(),
                        reply,
                        reply.length,
                        USB_TIMEOUT_MS);
            }
            if (n >= 3 && reply[0] == FEATURES_REPORT_ID && reply[1] == expectedCmd) {
                return reply;
            }
        }
        return null;
    }

    private boolean sendFeatureReport(byte[] report) {
        synchronized (usbWriteLock) {
            if (stopped || hidInterface == null || report == null) {
                return false;
            }
            int sent = connection.controlTransfer(
                    USB_REQ_TYPE_CLASS_IF_OUT,
                    HID_REQ_SET_REPORT,
                    HID_RT_FEATURE | (report[0] & 0xFF),
                    hidInterface.getId(),
                    report,
                    report.length,
                    USB_TIMEOUT_MS);
            return sent >= 0;
        }
    }

    @Override
    public void steamHaptic(byte[] report) {
        if (stopped || report == null || report.length == 0) {
            return;
        }
        int expected = hapticReportSize(report[0]);
        if (expected == 0 || report.length != expected) {
            return;
        }
        synchronized (usbWriteLock) {
            if (stopped || hidInterface == null) {
                return;
            }
            if (outEndpoint != null) {
                connection.bulkTransfer(outEndpoint, report, report.length, USB_TIMEOUT_MS);
            } else {
                connection.controlTransfer(
                        USB_REQ_TYPE_CLASS_IF_OUT,
                        HID_REQ_SET_REPORT,
                        HID_RT_OUTPUT | (report[0] & 0xFF),
                        hidInterface.getId(),
                        report,
                        report.length,
                        USB_TIMEOUT_MS);
            }
        }
    }

    @Override
    public void steamSettings(byte command, byte[] triples) {
        if (stopped) {
            return;
        }
        byte[] feature = encodeSettingsFeatureReport(command, triples);
        if (feature != null) {
            sendFeatureReport(feature);
        }
    }

    @Override
    public void setMotionEventState(byte motionType, short reportRateHz) {
        if (motionType == MoonBridge.LI_MOTION_TYPE_ACCEL) {
            accelEnabled = reportRateHz != 0;
        } else if (motionType == MoonBridge.LI_MOTION_TYPE_GYRO) {
            gyroEnabled = reportRateHz != 0;
        } else {
            return;
        }
        boolean wantImu = accelEnabled || gyroEnabled;
        if (wantImu != imuActive) {
            imuActive = wantImu;
            int mode = wantImu ? IMU_MODE_GYRO_ACCEL : 0;
            sendFeatureReport(buildFeatureRequest(
                    CMD_SET_SETTINGS_VALUES,
                    SETTING_IMU_MODE,
                    (byte) (mode & 0xFF),
                    (byte) ((mode >> 8) & 0xFF)));
        }
    }

    @Override
    public void rumble(short lowFreqMotor, short highFreqMotor) {
        // Real SC26 haptics arrive via 0x5504 steamHaptic(); fallback rumble is unused.
    }

    @Override
    public void rumbleTriggers(short leftTrigger, short rightTrigger) {
        // SC26 has no separate trigger motors.
    }

    private void readLoop() {
        int packetSize = Math.max(FEATURE_REPORT_SIZE, inEndpoint.getMaxPacketSize());
        byte[] buffer = new byte[packetSize];
        while (!stopped && !Thread.currentThread().isInterrupted()) {
            int len = connection.bulkTransfer(inEndpoint, buffer, buffer.length, READ_TIMEOUT_MS);
            if (len <= 0) {
                continue;
            }
            handleReport(buffer, len);
        }
    }

    /** Decodes one raw HID input ({@code 0x42}) or battery ({@code 0x43}) report and notifies the listener. */
    void handleReport(byte[] report, int len) {
        if (len >= INPUT_REPORT_SIZE && report[0] == INPUT_REPORT_ID) {
            int rawButtons = readLeInt(report, 2);
            buttonFlags = decodeButtons(rawButtons);
            leftTrigger = triggerToFloat(readLeShort(report, 6));
            rightTrigger = triggerToFloat(readLeShort(report, 8));
            leftStickX = stickToFloat(readLeShort(report, 10));
            // Android UsbDriverListener uses downward-positive Y (negated back to upward-positive by normalizeUsbAxes).
            leftStickY = -stickToFloat(readLeShort(report, 12));
            rightStickX = stickToFloat(readLeShort(report, 14));
            rightStickY = -stickToFloat(readLeShort(report, 16));
            reportInput();

            stepTrackpad((byte) 0, (rawButtons & SC26_BTN_LEFT_PAD_TOUCH) != 0,
                    readLeShort(report, 18), readLeShort(report, 20), readLeU16(report, 22));
            stepTrackpad((byte) 1, (rawButtons & SC26_BTN_RIGHT_PAD_TOUCH) != 0,
                    readLeShort(report, 24), readLeShort(report, 26), readLeU16(report, 28));

            if (accelEnabled) {
                float ax = readLeShort(report, 34) * ACCEL_SCALE;
                float ay = readLeShort(report, 36) * ACCEL_SCALE;
                float az = readLeShort(report, 38) * ACCEL_SCALE;
                listener.reportControllerMotion(getControllerId(), MoonBridge.LI_MOTION_TYPE_ACCEL, ax, az, -ay);
            }
            if (gyroEnabled) {
                float gx = readLeShort(report, 40) * GYRO_SCALE;
                float gy = readLeShort(report, 42) * GYRO_SCALE;
                float gz = readLeShort(report, 44) * GYRO_SCALE;
                listener.reportControllerMotion(getControllerId(), MoonBridge.LI_MOTION_TYPE_GYRO, gx, gz, -gy);
            }
        } else if (len >= BATTERY_REPORT_SIZE && report[0] == BATTERY_REPORT_ID) {
            byte state;
            switch (report[1] & 0xFF) {
                case 1: state = MoonBridge.LI_BATTERY_STATE_DISCHARGING; break;
                case 2: state = MoonBridge.LI_BATTERY_STATE_CHARGING; break;
                case 3: state = MoonBridge.LI_BATTERY_STATE_NOT_CHARGING; break;
                case 4: state = MoonBridge.LI_BATTERY_STATE_FULL; break;
                default: state = MoonBridge.LI_BATTERY_STATE_UNKNOWN; break;
            }
            byte pct = (byte) Math.min(100, report[2] & 0xFF);
            if (state != lastBatteryState || pct != lastBatteryPercent) {
                lastBatteryState = state;
                lastBatteryPercent = pct;
                listener.reportControllerBattery(getControllerId(), state, pct);
            }
        }
    }

    private void stepTrackpad(byte pad, boolean touched, short rawX, short rawY, int rawPressure) {
        int idx = pad & 1;
        if (touched) {
            float x = clampUnit((rawX + 32768) / 65535.0f);
            float y = clampUnit((32768 - rawY) / 65535.0f);
            float p = clampUnit(Math.min(65535, rawPressure << 1) / 65535.0f);
            byte event;
            if (!padActive[idx]) {
                padActive[idx] = true;
                event = MoonBridge.LI_TOUCH_EVENT_DOWN;
            } else if (lastPadX[idx] != x || lastPadY[idx] != y || lastPadP[idx] != p) {
                event = MoonBridge.LI_TOUCH_EVENT_MOVE;
            } else {
                return;
            }
            lastPadX[idx] = x;
            lastPadY[idx] = y;
            lastPadP[idx] = p;
            listener.reportControllerTouch(getControllerId(), event, pad, idx, x, y, p);
        } else if (padActive[idx]) {
            padActive[idx] = false;
            lastPadP[idx] = 0.0f;
            listener.reportControllerTouch(
                    getControllerId(), MoonBridge.LI_TOUCH_EVENT_UP, pad, idx, lastPadX[idx], lastPadY[idx], 0.0f);
        }
    }
}
