package com.limelight.binding.input.haptics;

import android.annotation.TargetApi;
import android.hardware.usb.UsbConstants;
import android.hardware.usb.UsbDevice;
import android.hardware.usb.UsbDeviceConnection;
import android.hardware.usb.UsbEndpoint;
import android.hardware.usb.UsbInterface;
import android.hardware.usb.UsbManager;
import android.hardware.usb.UsbRequest;
import android.os.Build;

import com.limelight.LimeLog;

import java.nio.ByteBuffer;
import java.util.ArrayDeque;
import java.util.List;
import java.util.concurrent.TimeoutException;
import java.util.function.Consumer;

/**
 * Output-only USB HID-PCM waveform haptics sink for Razer Kishi V2 / Ultra Sensa HD controllers.
 *
 * <p>Claims ONLY the dedicated haptics interface (interface 3, alt 0, HID, 1x 64-byte OUT
 * interrupt endpoint) with {@code force = false} so Android's kernel input driver retains normal
 * gamepad ownership and no second gamepad slot is ever created. Uses API 26+ {@link UsbRequest}
 * with bounded {@code requestWait(100)} and 30 ms staleness/idle bounds.
 *
 * <p>Wire-format constants originate from {@code Geocld/PeaSyo} (AGPL-3.0, wire-format facts only);
 * output-only companion architecture follows {@code qiin2333/moonlight-vplus}
 * ({@code KishiUsbHapticsSink.kt}, GPL-3.0).
 */
@TargetApi(26)
public final class KishiUsbHapticsSink implements WaveformHapticsSink {
    private static final int MAX_QUEUED_PACKETS = 10; // ~30 ms at 3 ms/packet
    private static final long STALE_PACKET_NS = 30_000_000L;
    private static final long IDLE_DISABLE_NS = 30_000_000L;
    private static final long USB_WAIT_TIMEOUT_MS = 100L;
    private static final long PACKET_PERIOD_NS = 3_000_000L;
    private static final int CONTROL_TIMEOUT_MS = 100;

    private static final int TEST_TONE_HZ = 150;
    private static final int TEST_CHANNEL_MS = 350;
    private static final int TEST_GAP_MS = 100;

    private static final class QueuedPacket {
        final byte[] data;
        final long queuedAtNs;

        QueuedPacket(byte[] data, long queuedAtNs) {
            this.data = data;
            this.queuedAtNs = queuedAtNs;
        }
    }

    private final UsbDeviceConnection connection;
    private final UsbInterface hapticsInterface;
    private final UsbEndpoint outEndpoint;
    private final KishiPcmEncoder encoder = new KishiPcmEncoder();
    private final Object queueLock = new Object();
    private final ArrayDeque<QueuedPacket> queue = new ArrayDeque<>();
    private final byte[] silence = KishiPcmEncoder.silencePacket();

    private boolean haveSequence;
    private int lastSequence;
    private volatile boolean operational = true;
    private volatile boolean stopped;
    private volatile boolean playbackActive;
    private volatile boolean testing;
    private volatile boolean testCancelRequested;
    private volatile Consumer<Boolean> playbackListener;

    private final Thread worker;
    private Thread testThread;

    private KishiUsbHapticsSink(
            UsbDeviceConnection connection, UsbInterface hapticsInterface, UsbEndpoint outEndpoint) {
        this.connection = connection;
        this.hapticsInterface = hapticsInterface;
        this.outEndpoint = outEndpoint;
        this.worker = new Thread(this::runOutput, "Kishi waveform output");
        this.worker.setDaemon(true);
        this.worker.start();
    }

    /**
     * Opens an output-only Kishi HID-PCM sink without detaching any kernel input driver.
     * Returns null if API < 26, permission is absent, the interface cannot be claimed cleanly
     * ({@code force = false}), or the HID-PCM endpoint is missing.
     */
    public static KishiUsbHapticsSink open(UsbManager usbManager, UsbDevice device) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O || usbManager == null || device == null) {
            return null;
        }
        if (!usbManager.hasPermission(device)) {
            return null;
        }
        UsbInterface target = findHapticsInterface(device);
        if (target == null) {
            return null;
        }
        UsbEndpoint endpoint = target.getEndpoint(0);
        UsbDeviceConnection conn = usbManager.openDevice(device);
        if (conn == null) {
            LimeLog.warning("Kishi USB haptics: openDevice returned null");
            return null;
        }
        // CRITICAL: force=false ensures we NEVER detach the kernel gamepad input driver.
        if (!conn.claimInterface(target, false)) {
            LimeLog.warning("Kishi USB haptics: non-forced claimInterface(3) declined");
            conn.close();
            return null;
        }
        LimeLog.info("Kishi USB waveform companion ready on interface " + target.getId());
        return new KishiUsbHapticsSink(conn, target, endpoint);
    }

    static UsbInterface findHapticsInterface(UsbDevice device) {
        for (int i = 0; i < device.getInterfaceCount(); i++) {
            UsbInterface iface = device.getInterface(i);
            if (iface.getId() != WaveformBackendRegistry.KishiUsbHapticProfile.HAPTICS_INTERFACE_ID
                    || iface.getAlternateSetting() != 0
                    || iface.getInterfaceClass() != UsbConstants.USB_CLASS_HID
                    || iface.getEndpointCount() != 1) {
                continue;
            }
            UsbEndpoint ep = iface.getEndpoint(0);
            if (ep.getDirection() == UsbConstants.USB_DIR_OUT
                    && ep.getType() == UsbConstants.USB_ENDPOINT_XFER_INT
                    && ep.getMaxPacketSize() == WaveformBackendRegistry.KishiUsbHapticProfile.HAPTICS_MAX_PACKET_SIZE) {
                return iface;
            }
        }
        return null;
    }

    @Override
    public boolean isOperational() {
        return operational && !stopped;
    }

    @Override
    public boolean isPlaybackActive() {
        return playbackActive;
    }

    @Override
    public void setOnPlaybackChanged(Consumer<Boolean> listener) {
        this.playbackListener = listener;
    }

    @Override
    public void offer(int sequence, byte[] pcm) {
        if (!isOperational() || pcm == null || pcm.length == 0 || pcm.length > 960 || (pcm.length & 3) != 0) {
            return;
        }
        long nowNs = System.nanoTime();
        synchronized (queueLock) {
            if (stopped || !operational) {
                return;
            }
            if (haveSequence && (sequence - lastSequence) <= 0) {
                return;
            }
            if (haveSequence && sequence != lastSequence + 1) {
                queue.clear();
                encoder.reset();
            }
            haveSequence = true;
            lastSequence = sequence;

            List<byte[]> encoded = encoder.encode(pcm);
            for (byte[] pkt : encoded) {
                while (queue.size() >= MAX_QUEUED_PACKETS) {
                    queue.pollFirst();
                }
                queue.addLast(new QueuedPacket(pkt, nowNs));
            }
            if (!encoded.isEmpty()) {
                queueLock.notifyAll();
            }
        }
    }

    @Override
    public boolean canTest() {
        return isOperational();
    }

    @Override
    public boolean isTesting() {
        return testing;
    }

    @Override
    public synchronized void testChannels() {
        if (!isOperational()) {
            return;
        }
        cancelTest();
        testCancelRequested = false;
        testing = true;
        Thread t = new Thread(this::runChannelTest, "Kishi waveform test");
        t.setDaemon(true);
        testThread = t;
        t.start();
    }

    @Override
    public synchronized void cancelTest() {
        testCancelRequested = true;
        Thread t = testThread;
        testThread = null;
        if (t != null && t != Thread.currentThread()) {
            t.interrupt();
            try {
                t.join(150);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        }
        testing = false;
    }

    private void runChannelTest() {
        try {
            KishiPcmEncoder testEncoder = new KishiPcmEncoder();
            int chunkMs = 5;
            int framesPerChunk = (KishiPcmEncoder.INPUT_SAMPLE_RATE_HZ * chunkMs) / 1000;
            byte[] buf = new byte[framesPerChunk * 4];
            int sampleIndex = 0;

            // Left channel pulse -> silent gap -> Right channel pulse.
            sampleIndex = streamTestSegment(testEncoder, buf, framesPerChunk, TEST_CHANNEL_MS / chunkMs, true, false, sampleIndex);
            sampleIndex = streamTestSegment(testEncoder, buf, framesPerChunk, TEST_GAP_MS / chunkMs, false, false, sampleIndex);
            streamTestSegment(testEncoder, buf, framesPerChunk, TEST_CHANNEL_MS / chunkMs, false, true, sampleIndex);
        } catch (InterruptedException ignored) {
            Thread.currentThread().interrupt();
        } finally {
            testing = false;
        }
    }

    private int streamTestSegment(
            KishiPcmEncoder testEncoder,
            byte[] buf,
            int framesPerChunk,
            int chunks,
            boolean leftOn,
            boolean rightOn,
            int sampleIndex) throws InterruptedException {
        for (int c = 0; c < chunks && !testCancelRequested && isOperational(); c++) {
            for (int f = 0; f < framesPerChunk; f++) {
                double theta = (2.0 * Math.PI * TEST_TONE_HZ * sampleIndex++) / KishiPcmEncoder.INPUT_SAMPLE_RATE_HZ;
                short sample = (short) Math.round(Math.sin(theta) * 24_000.0);
                short l = leftOn ? sample : 0;
                short r = rightOn ? sample : 0;
                int off = f * 4;
                buf[off] = (byte) (l & 0xFF);
                buf[off + 1] = (byte) ((l >>> 8) & 0xFF);
                buf[off + 2] = (byte) (r & 0xFF);
                buf[off + 3] = (byte) ((r >>> 8) & 0xFF);
            }
            List<byte[]> packets = testEncoder.encode(buf);
            long nowNs = System.nanoTime();
            synchronized (queueLock) {
                for (byte[] pkt : packets) {
                    while (queue.size() >= MAX_QUEUED_PACKETS) {
                        queue.pollFirst();
                    }
                    queue.addLast(new QueuedPacket(pkt, nowNs));
                }
                if (!packets.isEmpty()) {
                    queueLock.notifyAll();
                }
            }
            Thread.sleep(5);
        }
        return sampleIndex;
    }

    private void runOutput() {
        UsbRequest request = new UsbRequest();
        if (!request.initialize(connection, outEndpoint)) {
            LimeLog.warning("Kishi USB haptics: UsbRequest.initialize failed");
            operational = false;
            cleanupUsb();
            return;
        }
        ByteBuffer txBuf = ByteBuffer.allocateDirect(KishiPcmEncoder.PACKET_BYTES);
        boolean motorsEnabled = false;
        long lastPacketSentNs = 0L;
        try {
            while (!stopped) {
                QueuedPacket next = null;
                synchronized (queueLock) {
                    while (!stopped && queue.isEmpty()) {
                        if (motorsEnabled) {
                            long elapsedNs = System.nanoTime() - lastPacketSentNs;
                            long remainingMs = (IDLE_DISABLE_NS - elapsedNs + 999_999L) / 1_000_000L;
                            if (remainingMs <= 0) {
                                break;
                            }
                            try {
                                queueLock.wait(remainingMs);
                            } catch (InterruptedException e) {
                                break;
                            }
                        } else {
                            try {
                                queueLock.wait();
                            } catch (InterruptedException e) {
                                break;
                            }
                        }
                    }
                    if (stopped) {
                        break;
                    }
                    long nowNs = System.nanoTime();
                    while (!queue.isEmpty()) {
                        QueuedPacket candidate = queue.pollFirst();
                        if (nowNs - candidate.queuedAtNs <= STALE_PACKET_NS) {
                            next = candidate;
                            break;
                        }
                    }
                }

                if (next == null) {
                    if (motorsEnabled && (System.nanoTime() - lastPacketSentNs) >= IDLE_DISABLE_NS) {
                        sendPacket(request, txBuf, silence);
                        setMotorsEnabled(false);
                        motorsEnabled = false;
                        updatePlaybackActive(false);
                    }
                    continue;
                }

                if (!motorsEnabled) {
                    if (!setMotorsEnabled(true)) {
                        operational = false;
                        break;
                    }
                    motorsEnabled = true;
                    updatePlaybackActive(true);
                }

                if (!sendPacket(request, txBuf, next.data)) {
                    operational = false;
                    break;
                }
                lastPacketSentNs = System.nanoTime();
                long waitNs = PACKET_PERIOD_NS / 2;
                if (waitNs > 0) {
                    try {
                        Thread.sleep(1);
                    } catch (InterruptedException ignored) {
                        // Exit check at loop top.
                    }
                }
            }
        } finally {
            if (motorsEnabled) {
                sendPacket(request, txBuf, silence);
                setMotorsEnabled(false);
            }
            updatePlaybackActive(false);
            request.close();
            cleanupUsb();
        }
    }

    private boolean sendPacket(UsbRequest request, ByteBuffer txBuf, byte[] packet) {
        txBuf.clear();
        txBuf.put(packet, 0, KishiPcmEncoder.PACKET_BYTES);
        txBuf.flip();
        if (!request.queue(txBuf)) {
            LimeLog.warning("Kishi USB haptics: UsbRequest.queue failed");
            return false;
        }
        try {
            UsbRequest completed = connection.requestWait(USB_WAIT_TIMEOUT_MS);
            if (completed != request) {
                request.cancel();
                return false;
            }
            return true;
        } catch (TimeoutException e) {
            request.cancel();
            LimeLog.warning("Kishi USB haptics: UsbRequest timed out");
            return false;
        }
    }

    private boolean setMotorsEnabled(boolean enabled) {
        int ifaceId = hapticsInterface.getId();
        if (enabled) {
            boolean ok = true;
            for (byte channel = 1; channel <= 2; channel++) {
                ok &= sendMotorControl(ifaceId, channel, (byte) 0x01);
                ok &= sendMotorControl(ifaceId, channel, (byte) 0x21);
            }
            return ok;
        }
        boolean ok = true;
        for (byte channel = 1; channel <= 2; channel++) {
            ok &= sendMotorControl(ifaceId, channel, (byte) 0x00);
        }
        return ok;
    }

    private boolean sendMotorControl(int ifaceId, byte channel, byte level) {
        byte[] report = new byte[]{0x00, channel, level};
        int sent = connection.controlTransfer(
                0x21, 0x09, 0x0300, ifaceId, report, report.length, CONTROL_TIMEOUT_MS);
        return sent == report.length;
    }

    private void updatePlaybackActive(boolean active) {
        if (playbackActive == active) {
            return;
        }
        playbackActive = active;
        Consumer<Boolean> listener = playbackListener;
        if (listener != null) {
            listener.accept(active);
        }
    }

    private void cleanupUsb() {
        try {
            connection.releaseInterface(hapticsInterface);
        } catch (RuntimeException ignored) {
        }
        try {
            connection.close();
        } catch (RuntimeException ignored) {
        }
    }

    @Override
    public void stop() {
        cancelTest();
        synchronized (queueLock) {
            if (stopped) {
                return;
            }
            stopped = true;
            operational = false;
            queue.clear();
            queueLock.notifyAll();
        }
        worker.interrupt();
        if (Thread.currentThread() != worker) {
            try {
                worker.join(300);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        }
    }
}
