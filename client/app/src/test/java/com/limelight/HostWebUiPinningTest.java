/**
 * Unit and Robolectric tests for HostWebUiActivity strict X.509 SHA-256 certificate pinning
 * (matching cert proceeds; mismatched, missing, or unpinned certs are strictly canceled),
 * URL validation, and HostMenu Web Console visibility.
 */
package com.limelight;

import android.app.Application;
import android.net.http.SslCertificate;

import com.limelight.computers.HostMenu;
import com.limelight.grid.PcGridAdapter;
import com.limelight.nvstream.http.ComputerDetails;
import com.limelight.nvstream.http.HostCapabilities;

import org.bouncycastle.asn1.x500.X500Name;
import org.bouncycastle.cert.jcajce.JcaX509CertificateConverter;
import org.bouncycastle.cert.jcajce.JcaX509v3CertificateBuilder;
import org.bouncycastle.operator.ContentSigner;
import org.bouncycastle.operator.jcajce.JcaContentSignerBuilder;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.annotation.Config;

import java.math.BigInteger;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.cert.X509Certificate;
import java.util.Date;

import static org.junit.Assert.*;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 33, application = Application.class)
public class HostWebUiPinningTest {

    private static final class RecordingSslErrorHandler implements HostWebUiActivity.SslDecisionHandler {
        int proceedCount;
        int cancelCount;

        @Override
        public void proceed() {
            proceedCount++;
        }

        @Override
        public void cancel() {
            cancelCount++;
        }
    }

    private static X509Certificate generateSelfSignedCert(String cn, long serial) throws Exception {
        KeyPairGenerator kpg = KeyPairGenerator.getInstance("RSA");
        kpg.initialize(2048);
        KeyPair kp = kpg.generateKeyPair();
        X500Name subject = new X500Name("CN=" + cn);
        Date now = new Date();
        Date expiry = new Date(now.getTime() + 86_400_000L);
        JcaX509v3CertificateBuilder builder = new JcaX509v3CertificateBuilder(
                subject, BigInteger.valueOf(serial), now, expiry, subject, kp.getPublic());
        ContentSigner signer = new JcaContentSignerBuilder("SHA256withRSA").build(kp.getPrivate());
        return new JcaX509CertificateConverter().getCertificate(builder.build(signer));
    }

    @Test
    public void matchingPinnedCertificateProceedsAndMismatchedIsRejected() throws Exception {
        X509Certificate pairedHostCert = generateSelfSignedCert("paired-host", 101L);
        X509Certificate attackerCert = generateSelfSignedCert("mitm-host", 202L);
        byte[] pinnedSha256 = HostWebUiActivity.sha256FingerprintFromDer(pairedHostCert.getEncoded());
        assertNotNull(pinnedSha256);
        assertEquals(32, pinnedSha256.length);

        // Matching X.509 cert -> proceeds cleanly.
        RecordingSslErrorHandler allowHandler = new RecordingSslErrorHandler();
        assertTrue(HostWebUiActivity.handlePinnedSslError(pinnedSha256, pairedHostCert, allowHandler));
        assertEquals(1, allowHandler.proceedCount);
        assertEquals(0, allowHandler.cancelCount);

        // Matching SslCertificate wrapper -> proceeds cleanly.
        RecordingSslErrorHandler allowWrapper = new RecordingSslErrorHandler();
        assertTrue(HostWebUiActivity.handlePinnedSslError(
                pinnedSha256, new SslCertificate(pairedHostCert), allowWrapper));
        assertEquals(1, allowWrapper.proceedCount);
        assertEquals(0, allowWrapper.cancelCount);

        // Mismatched certificate -> strictly canceled, NEVER proceeds.
        RecordingSslErrorHandler rejectHandler = new RecordingSslErrorHandler();
        assertFalse(HostWebUiActivity.handlePinnedSslError(pinnedSha256, attackerCert, rejectHandler));
        assertEquals(0, rejectHandler.proceedCount);
        assertEquals(1, rejectHandler.cancelCount);

        // Mismatched SslCertificate wrapper -> strictly canceled.
        RecordingSslErrorHandler rejectWrapper = new RecordingSslErrorHandler();
        assertFalse(HostWebUiActivity.handlePinnedSslError(
                pinnedSha256, new SslCertificate(attackerCert), rejectWrapper));
        assertEquals(0, rejectWrapper.proceedCount);
        assertEquals(1, rejectWrapper.cancelCount);
    }

    @Test
    public void missingPinnedOrPresentedCertificateAlwaysCancels() throws Exception {
        X509Certificate cert = generateSelfSignedCert("some-host", 303L);
        byte[] pinned = HostWebUiActivity.sha256FingerprintFromDer(cert.getEncoded());

        RecordingSslErrorHandler noPresented = new RecordingSslErrorHandler();
        assertFalse(HostWebUiActivity.handlePinnedSslError(pinned, (X509Certificate) null, noPresented));
        assertEquals(0, noPresented.proceedCount);
        assertEquals(1, noPresented.cancelCount);

        RecordingSslErrorHandler noPin = new RecordingSslErrorHandler();
        assertFalse(HostWebUiActivity.handlePinnedSslError(null, cert, noPin));
        assertEquals(0, noPin.proceedCount);
        assertEquals(1, noPin.cancelCount);

        RecordingSslErrorHandler shortPin = new RecordingSslErrorHandler();
        assertFalse(HostWebUiActivity.handlePinnedSslError(new byte[16], cert, shortPin));
        assertEquals(0, shortPin.proceedCount);
        assertEquals(1, shortPin.cancelCount);

        assertNull(HostWebUiActivity.sha256FingerprintFromDer(new byte[]{1, 2, 3}));
        assertNull(HostWebUiActivity.sha256FingerprintFromDer(null));
    }

    @Test
    public void webUiUrlValidationAllowsOnlyHttpsWithHost() {
        assertTrue(HostWebUiActivity.isAllowedWebUiUrl("https://192.168.4.10:47990/"));
        assertTrue(HostWebUiActivity.isAllowedWebUiUrl("https://[fe80::1]:47990/"));
        assertFalse(HostWebUiActivity.isAllowedWebUiUrl("http://192.168.4.10:47990/"));
        assertFalse(HostWebUiActivity.isAllowedWebUiUrl("file:///etc/passwd"));
        assertFalse(HostWebUiActivity.isAllowedWebUiUrl("javascript:alert(1)"));
        assertFalse(HostWebUiActivity.isAllowedWebUiUrl(""));
        assertFalse(HostWebUiActivity.isAllowedWebUiUrl(null));
    }

    @Test
    public void hostMenuOffersWebUiOnlyForOnlinePairedHostWithUrl() throws Exception {
        ComputerDetails online = new ComputerDetails();
        online.state = ComputerDetails.State.ONLINE;
        online.activeAddress = new ComputerDetails.AddressTuple("192.168.1.25", 47989);
        online.httpsPort = 47984;
        online.caps = HostCapabilities.UNKNOWN;

        // Without a paired serverCert, HostMenu does not offer the TLS-pinned embedded viewer.
        assertFalse(HostMenu.offersWebUi(online, PcGridAdapter.RowState.READY));

        online.serverCert = generateSelfSignedCert("paired-pc", 404L);
        assertTrue(HostMenu.offersWebUi(online, PcGridAdapter.RowState.READY));
        assertTrue(HostMenu.offersWebUi(online, PcGridAdapter.RowState.RUNNING));
        assertFalse(HostMenu.offersWebUi(online, PcGridAdapter.RowState.OFFLINE));
        assertFalse(HostMenu.offersWebUi(online, PcGridAdapter.RowState.NOT_PAIRED));
    }
}
