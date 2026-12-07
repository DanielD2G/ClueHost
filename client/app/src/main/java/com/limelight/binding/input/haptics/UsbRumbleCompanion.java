/**
 * Passive output-only USB rumble companion coordinator for Android-owned gamepads whose rumble
 * motors live on a separate vendor HID interface (starting with GameSir G8+ MFi Android mode).
 */
package com.limelight.binding.input.haptics;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.hardware.input.InputManager;
import android.hardware.usb.UsbDevice;
import android.hardware.usb.UsbManager;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;

import com.limelight.LimeLog;
import com.limelight.binding.input.ControllerHandler;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArraySet;
import java.util.function.Predicate;

/**
 * Output-only USB rumble companion coordinator mirroring {@link UsbWaveformCompanion}.
 *
 * <p>Pairs a matching attached USB controller (such as GameSir G8+ MFi in Android mode,
 * {@code 3537:0112}) with its assigned Android {@link android.view.InputDevice} player slot,
 * claims only its vendor HID rumble interface via {@link GameSirHidRumbleSink} without taking
 * ownership of gamepad input, requests USB permission at most once per stream attachment, and
 * yields immediately whenever USB forwarding claims the device.
 */
public final class UsbRumbleCompanion {
    static final String ACTION_RUMBLE_USB_PERMISSION =
            "com.limelight.RUMBLE_COMPANION_USB_PERMISSION";

    private static final CopyOnWriteArraySet<UsbRumbleCompanion> activeInstances =
            new CopyOnWriteArraySet<>();

    private final Context appContext;
    private final UsbManager usbManager;
    private final InputManager inputManager;
    private final ControllerHandler controllerHandler;
    private final Predicate<UsbDevice> isForwarded;
    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final Runnable slotTopologyListener = () -> mainHandler.post(this::refresh);

    private final Map<String, CompanionBinding> activeCompanions = new HashMap<>();
    private final Map<String, GameSirHidRumbleSink> stoppingCompanions = new ConcurrentHashMap<>();
    private final Set<String> forwardedDeviceKeys = Collections.synchronizedSet(new HashSet<>());
    private final Set<String> permissionRequestedKeys = new HashSet<>();
    private final Set<String> failedDeviceKeys = new HashSet<>();

    private volatile boolean started;
    private volatile boolean stopped;

    private static final class CompanionBinding {
        final short playerSlot;
        final GameSirHidRumbleSink sink;

        CompanionBinding(short playerSlot, GameSirHidRumbleSink sink) {
            this.playerSlot = playerSlot;
            this.sink = sink;
        }
    }

    private final BroadcastReceiver usbReceiver = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            if (intent == null || stopped) {
                return;
            }
            String action = intent.getAction();
            if (ACTION_RUMBLE_USB_PERMISSION.equals(action)) {
                refresh();
            } else if (UsbManager.ACTION_USB_DEVICE_ATTACHED.equals(action)
                    || UsbManager.ACTION_USB_DEVICE_DETACHED.equals(action)) {
                if (UsbManager.ACTION_USB_DEVICE_DETACHED.equals(action)) {
                    UsbDevice dev = extractUsbDevice(intent);
                    if (dev != null && dev.getDeviceName() != null) {
                        String key = dev.getDeviceName();
                        forwardedDeviceKeys.remove(key);
                        synchronized (UsbRumbleCompanion.this) {
                            permissionRequestedKeys.remove(key);
                            failedDeviceKeys.remove(key);
                        }
                    }
                }
                refresh();
            }
        }
    };

    private final InputManager.InputDeviceListener inputDeviceListener = new InputManager.InputDeviceListener() {
        @Override public void onInputDeviceAdded(int deviceId) { refresh(); }
        @Override public void onInputDeviceRemoved(int deviceId) { refresh(); }
        @Override public void onInputDeviceChanged(int deviceId) { refresh(); }
    };

    public UsbRumbleCompanion(
            Context context,
            ControllerHandler controllerHandler,
            Predicate<UsbDevice> isForwarded) {
        this.appContext = context.getApplicationContext();
        this.usbManager = (UsbManager) this.appContext.getSystemService(Context.USB_SERVICE);
        this.inputManager = (InputManager) this.appContext.getSystemService(Context.INPUT_SERVICE);
        this.controllerHandler = controllerHandler;
        this.isForwarded = isForwarded != null ? isForwarded : dev -> false;
    }

    public synchronized void start() {
        if (started || stopped) {
            return;
        }
        started = true;
        activeInstances.add(this);
        IntentFilter filter = new IntentFilter();
        filter.addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED);
        filter.addAction(UsbManager.ACTION_USB_DEVICE_DETACHED);
        filter.addAction(ACTION_RUMBLE_USB_PERMISSION);
        registerUsbReceiver(filter);
        if (inputManager != null) {
            inputManager.registerInputDeviceListener(inputDeviceListener, mainHandler);
        }
        if (controllerHandler != null) {
            controllerHandler.addSlotTopologyListener(slotTopologyListener);
        }
        refresh();
    }

    @android.annotation.SuppressLint("UnspecifiedRegisterReceiverFlag")
    private void registerUsbReceiver(IntentFilter filter) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            appContext.registerReceiver(usbReceiver, filter, Context.RECEIVER_NOT_EXPORTED);
        } else {
            appContext.registerReceiver(usbReceiver, filter);
        }
    }

    public synchronized void stop() {
        if (stopped) {
            return;
        }
        stopped = true;
        activeInstances.remove(this);
        forwardedDeviceKeys.clear();
        if (controllerHandler != null) {
            controllerHandler.removeSlotTopologyListener(slotTopologyListener);
        }
        if (started) {
            started = false;
            try {
                appContext.unregisterReceiver(usbReceiver);
            } catch (RuntimeException ignored) {
            }
            if (inputManager != null) {
                try {
                    inputManager.unregisterInputDeviceListener(inputDeviceListener);
                } catch (RuntimeException ignored) {
                }
            }
        }
        for (CompanionBinding binding : new ArrayList<>(activeCompanions.values())) {
            binding.sink.setOnFailure(null);
            if (controllerHandler != null) {
                controllerHandler.unregisterCompanionRumbleSink(binding.playerSlot, binding.sink);
            }
            binding.sink.stop();
        }
        activeCompanions.clear();
        stoppingCompanions.clear();
        permissionRequestedKeys.clear();
        failedDeviceKeys.clear();
    }

    /**
     * Releases any active USB rumble companion for {@code device} across all active in-process
     * instances and holds it unclaimed while USB forwarding owns the device.
     */
    public static void releaseActiveDevice(UsbDevice device) {
        if (device == null) {
            return;
        }
        for (UsbRumbleCompanion companion : activeInstances) {
            companion.releaseDeviceForForwarding(device);
        }
    }

    /**
     * Waits boundedly off the main thread for any tearing-down USB rumble companion on
     * {@code device} to finish {@code releaseInterface} and {@code close} before usbfs attach.
     */
    public static boolean awaitDeviceRelease(UsbDevice device, long timeoutMs) {
        if (device == null) {
            return true;
        }
        boolean allReleased = true;
        for (UsbRumbleCompanion companion : activeInstances) {
            if (!companion.awaitDeviceReleaseLocal(device, timeoutMs)) {
                allReleased = false;
            }
        }
        return allReleased;
    }

    /** Clears forwarding holds for {@code device} and refreshes companions if still attached. */
    public static void onForwardingEnded(UsbDevice device) {
        if (device == null || device.getDeviceName() == null) {
            return;
        }
        String key = device.getDeviceName();
        for (UsbRumbleCompanion companion : activeInstances) {
            if (companion.forwardedDeviceKeys.remove(key)) {
                companion.mainHandler.post(companion::refresh);
            }
        }
    }

    /** Clears all forwarding holds across active instances and refreshes attached devices. */
    public static void clearForwardingHolds() {
        for (UsbRumbleCompanion companion : activeInstances) {
            boolean cleared;
            synchronized (companion.forwardedDeviceKeys) {
                cleared = !companion.forwardedDeviceKeys.isEmpty();
                companion.forwardedDeviceKeys.clear();
            }
            if (cleared) {
                companion.mainHandler.post(companion::refresh);
            }
        }
    }

    synchronized void releaseDeviceForForwarding(UsbDevice device) {
        if (stopped || device == null || device.getDeviceName() == null) {
            return;
        }
        String key = device.getDeviceName();
        forwardedDeviceKeys.add(key);
        CompanionBinding binding = activeCompanions.remove(key);
        if (binding != null) {
            binding.sink.setOnFailure(null);
            if (controllerHandler != null) {
                controllerHandler.unregisterCompanionRumbleSink(binding.playerSlot, binding.sink);
            }
            stoppingCompanions.put(key, binding.sink);
            binding.sink.stopAsync();
        }
    }

    boolean awaitDeviceReleaseLocal(UsbDevice device, long timeoutMs) {
        if (device == null || device.getDeviceName() == null) {
            return true;
        }
        String key = device.getDeviceName();
        GameSirHidRumbleSink stopping = stoppingCompanions.get(key);
        if (stopping == null) {
            return true;
        }
        boolean finished = stopping.awaitShutdown(timeoutMs);
        if (finished) {
            stoppingCompanions.remove(key, stopping);
        }
        return finished;
    }

    /** Re-scans attached USB devices and binds or tears down output-only rumble companions. */
    public synchronized void refresh() {
        if (stopped || usbManager == null || controllerHandler == null || !controllerHandler.isRumbleAllowed()) {
            return;
        }
        Map<String, UsbDevice> deviceMap;
        try {
            deviceMap = usbManager.getDeviceList();
        } catch (RuntimeException e) {
            return;
        }
        if (deviceMap == null) {
            deviceMap = Collections.emptyMap();
        }

        Set<String> seenKeys = new HashSet<>();
        for (UsbDevice dev : deviceMap.values()) {
            if (!GameSirHidRumbleSink.matches(dev)) {
                continue;
            }
            String key = dev.getDeviceName();
            if (key == null) {
                continue;
            }
            seenKeys.add(key);

            boolean forwarded = forwardedDeviceKeys.contains(key) || isForwarded.test(dev);
            short slot = controllerHandler.findUniqueInputSlotForUsb(
                    GameSirHidRumbleSink.VENDOR_ID, GameSirHidRumbleSink.PRODUCT_ID);
            if (forwarded || slot < 0 || failedDeviceKeys.contains(key)) {
                teardownCompanionLocked(key);
                continue;
            }

            CompanionBinding existing = activeCompanions.get(key);
            if (existing != null && existing.sink.isOperational() && existing.playerSlot == slot) {
                continue;
            }

            if (!usbManager.hasPermission(dev)) {
                teardownCompanionLocked(key);
                if (permissionRequestedKeys.add(key)) {
                    requestPermissionLocked(dev);
                }
                continue;
            }

            teardownCompanionLocked(key);
            GameSirHidRumbleSink sink = GameSirHidRumbleSink.open(usbManager, dev);
            if (sink == null) {
                failedDeviceKeys.add(key);
                continue;
            }
            sink.setOnFailure(() -> mainHandler.post(() -> handleCompanionFailure(key, slot, sink)));
            activeCompanions.put(key, new CompanionBinding(slot, sink));
            controllerHandler.registerCompanionRumbleSink(slot, sink);
        }

        for (String existingKey : new ArrayList<>(activeCompanions.keySet())) {
            if (!seenKeys.contains(existingKey)) {
                teardownCompanionLocked(existingKey);
            }
        }
        failedDeviceKeys.retainAll(seenKeys);
        permissionRequestedKeys.retainAll(seenKeys);
    }

    private void requestPermissionLocked(UsbDevice dev) {
        int flags = PendingIntent.FLAG_UPDATE_CURRENT;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            flags |= PendingIntent.FLAG_MUTABLE;
        }
        Intent intent = new Intent(ACTION_RUMBLE_USB_PERMISSION);
        intent.setPackage(appContext.getPackageName());
        PendingIntent pi = PendingIntent.getBroadcast(appContext, dev.getDeviceId(), intent, flags);
        try {
            usbManager.requestPermission(dev, pi);
        } catch (RuntimeException e) {
            LimeLog.warning("Rumble companion USB permission request failed: " + e.getMessage());
        }
    }

    private synchronized void handleCompanionFailure(
            String key, short slot, GameSirHidRumbleSink failedSink) {
        if (stopped) {
            return;
        }
        CompanionBinding cur = activeCompanions.get(key);
        if (cur != null && cur.sink == failedSink) {
            activeCompanions.remove(key);
            failedDeviceKeys.add(key);
            if (controllerHandler != null) {
                controllerHandler.unregisterCompanionRumbleSink(slot, failedSink);
            }
        }
    }

    @SuppressWarnings("deprecation")
    private static UsbDevice extractUsbDevice(Intent intent) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return intent.getParcelableExtra(UsbManager.EXTRA_DEVICE, UsbDevice.class);
        }
        return intent.getParcelableExtra(UsbManager.EXTRA_DEVICE);
    }

    private void teardownCompanionLocked(String deviceKey) {
        GameSirHidRumbleSink stopping = stoppingCompanions.remove(deviceKey);
        if (stopping != null) {
            stopping.awaitShutdown(300L);
        }
        CompanionBinding binding = activeCompanions.remove(deviceKey);
        if (binding != null) {
            binding.sink.setOnFailure(null);
            if (controllerHandler != null) {
                controllerHandler.unregisterCompanionRumbleSink(binding.playerSlot, binding.sink);
            }
            binding.sink.stop();
        }
    }
}
