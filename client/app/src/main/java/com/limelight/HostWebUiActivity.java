/**
 * Embedded TLS-pinned WebView viewer for the paired host's Web Console (e.g. Rubylight Web UI
 * on https://<host>:47990). Strictly pins SSL error handling against the paired host's X.509
 * certificate SHA-256 fingerprint and rejects any mismatched or unknown certificate.
 *
 * Adapted in concept from Moonlight V+ (https://github.com/qiin2333/moonlight-vplus,
 * SunshineWebUiActivity.kt, GPL-3.0), hardened to strict fail-closed certificate pinning.
 */
package com.limelight;

import android.annotation.SuppressLint;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.net.Uri;
import android.net.http.SslCertificate;
import android.net.http.SslError;
import android.os.Build;
import android.os.Bundle;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.HttpAuthHandler;
import android.webkit.SslErrorHandler;
import android.webkit.WebChromeClient;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;

import com.limelight.nvstream.http.ComputerDetails;
import com.limelight.ui.NavigationDialogBuilder;
import com.limelight.ui.NightjarActivity;
import com.limelight.utils.ServerHelper;
import com.limelight.utils.UiHelper;

import java.io.ByteArrayInputStream;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.security.cert.CertificateEncodingException;
import java.security.cert.CertificateException;
import java.security.cert.CertificateFactory;
import java.security.cert.X509Certificate;

/**
 * Opens a paired host's HTTPS Web Console inside Nightjar with strict X.509 SHA-256 certificate
 * pinning and a toolbar fallback to open the URL in the system browser.
 */
public class HostWebUiActivity extends NightjarActivity {
    public static final String EXTRA_URL = "com.limelight.HostWebUi.URL";
    public static final String EXTRA_TITLE = "com.limelight.HostWebUi.TITLE";
    public static final String EXTRA_SERVER_CERT_DER = "com.limelight.HostWebUi.SERVER_CERT_DER";

    private WebView webView;
    private ProgressBar progressBar;
    private TextView titleView;
    private String initialUrl;
    private byte[] pinnedCertSha256;
    private boolean certMismatchAlertShown;

    /** Creates an intent to open {@code url} pinned to {@code serverCert}'s DER encoding. */
    public static Intent createIntent(Context context, String url, String hostTitle, X509Certificate serverCert) {
        byte[] der = null;
        if (serverCert != null) {
            try {
                der = serverCert.getEncoded();
            } catch (CertificateEncodingException e) {
                LimeLog.warning("HostWebUiActivity: could not encode paired server cert: " + e.getMessage());
            }
        }
        return createIntent(context, url, hostTitle, der);
    }

    /** Creates an intent to open {@code url} pinned to {@code serverCertDer}. */
    public static Intent createIntent(Context context, String url, String hostTitle, byte[] serverCertDer) {
        Intent intent = new Intent(context, HostWebUiActivity.class);
        intent.putExtra(EXTRA_URL, url);
        if (hostTitle != null) {
            intent.putExtra(EXTRA_TITLE, hostTitle);
        }
        if (serverCertDer != null && serverCertDer.length > 0) {
            intent.putExtra(EXTRA_SERVER_CERT_DER, serverCertDer);
        }
        return intent;
    }

    /** Convenience launcher for a {@link ComputerDetails} entry. Returns false if no Web UI URL exists. */
    public static boolean openForComputer(Context context, ComputerDetails computer) {
        if (computer == null) {
            return false;
        }
        String url = ServerHelper.getHostSettingsUrl(computer);
        if (url == null) {
            return false;
        }
        context.startActivity(createIntent(context, url, computer.displayName(), computer.serverCert));
        return true;
    }

    /**
     * Parses DER-encoded X.509 certificate bytes and returns their 32-byte SHA-256 fingerprint,
     * or null if invalid or empty.
     */
    public static byte[] sha256FingerprintFromDer(byte[] certDer) {
        if (certDer == null || certDer.length == 0) {
            return null;
        }
        try {
            X509Certificate cert = (X509Certificate) CertificateFactory.getInstance("X.509")
                    .generateCertificate(new ByteArrayInputStream(certDer));
            return sha256(cert.getEncoded());
        } catch (CertificateException | ClassCastException e) {
            return null;
        }
    }

    /**
     * Constant-time verification that {@code presented} matches {@code pinnedSha256}.
     * Always returns false when either input is missing, invalid, or mismatched.
     */
    public static boolean matchesPinnedCertificate(byte[] pinnedSha256, X509Certificate presented) {
        if (pinnedSha256 == null || pinnedSha256.length != 32 || presented == null) {
            return false;
        }
        try {
            byte[] actual = sha256(presented.getEncoded());
            return MessageDigest.isEqual(pinnedSha256, actual);
        } catch (CertificateEncodingException e) {
            return false;
        }
    }

    /**
     * Extracts the underlying {@link X509Certificate} from an Android {@link SslCertificate}
     * across API 25–37+.
     */
    public static X509Certificate extractX509Certificate(SslCertificate sslCertificate) {
        if (sslCertificate == null) {
            return null;
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            X509Certificate direct = sslCertificate.getX509Certificate();
            if (direct != null) {
                return direct;
            }
        }
        Bundle state = SslCertificate.saveState(sslCertificate);
        if (state == null) {
            return null;
        }
        byte[] der = state.getByteArray("x509-certificate");
        if (der == null || der.length == 0) {
            return null;
        }
        try {
            return (X509Certificate) CertificateFactory.getInstance("X.509")
                    .generateCertificate(new ByteArrayInputStream(der));
        } catch (CertificateException | ClassCastException e) {
            return null;
        }
    }

    /** Minimal callback abstraction over Android's package-private-constructor {@link SslErrorHandler}. */
    public interface SslDecisionHandler {
        void proceed();
        void cancel();
    }

    /**
     * Strictly enforces X.509 SHA-256 certificate pinning AND same-origin host scoping for a
     * WebView SSL error: calls {@link SslDecisionHandler#proceed()} ONLY when {@code errorUrl}
     * matches {@code initialUrl}'s HTTPS origin (scheme, host, effective port) AND {@code presented}
     * matches {@code pinnedSha256}. Unconditionally calls {@link SslDecisionHandler#cancel()} otherwise.
     *
     * @return {@code true} if same-origin + pinned certificate matched and proceeded; {@code false} if rejected.
     */
    public static boolean handlePinnedSslError(String initialUrl, String errorUrl,
                                               byte[] pinnedSha256, X509Certificate presented,
                                               SslDecisionHandler handler) {
        if (isSameHostOrigin(initialUrl, errorUrl) && matchesPinnedCertificate(pinnedSha256, presented)) {
            handler.proceed();
            return true;
        }
        handler.cancel();
        return false;
    }

    /** Overload accepting an {@link X509Certificate} directly when the caller already verified origin. */
    public static boolean handlePinnedSslError(byte[] pinnedSha256, X509Certificate presented,
                                               SslDecisionHandler handler) {
        if (matchesPinnedCertificate(pinnedSha256, presented)) {
            handler.proceed();
            return true;
        }
        handler.cancel();
        return false;
    }

    /** Overload accepting Android's {@link SslCertificate} directly with origin verification. */
    public static boolean handlePinnedSslError(String initialUrl, String errorUrl,
                                               byte[] pinnedSha256, SslCertificate sslCertificate,
                                               SslDecisionHandler handler) {
        return handlePinnedSslError(initialUrl, errorUrl, pinnedSha256,
                extractX509Certificate(sslCertificate), handler);
    }

    /** Overload accepting Android's {@link SslCertificate} directly. */
    public static boolean handlePinnedSslError(byte[] pinnedSha256, SslCertificate sslCertificate,
                                               SslDecisionHandler handler) {
        return handlePinnedSslError(pinnedSha256, extractX509Certificate(sslCertificate), handler);
    }

    /** Overload accepting Android's {@link SslCertificate} and {@link SslErrorHandler} directly. */
    public static boolean handlePinnedSslError(String initialUrl, String errorUrl,
                                               byte[] pinnedSha256, SslCertificate sslCertificate,
                                               SslErrorHandler handler) {
        return handlePinnedSslError(initialUrl, errorUrl, pinnedSha256,
                extractX509Certificate(sslCertificate),
                new SslDecisionHandler() {
                    @Override public void proceed() { handler.proceed(); }
                    @Override public void cancel() { handler.cancel(); }
                });
    }

    /** Validates that {@code url} is a non-empty HTTPS URL before loading in WebView. */
    public static boolean isAllowedWebUiUrl(String url) {
        if (url == null || url.isEmpty()) {
            return false;
        }
        Uri parsed = Uri.parse(url);
        return "https".equalsIgnoreCase(parsed.getScheme())
                && parsed.getHost() != null
                && !parsed.getHost().isEmpty();
    }

    /**
     * Returns true only when both URLs are valid HTTPS URLs sharing the same case-insensitive
     * host and effective TCP port (defaulting to 443).
     */
    public static boolean isSameHostOrigin(String initialUrl, String candidateUrl) {
        if (!isAllowedWebUiUrl(initialUrl) || !isAllowedWebUiUrl(candidateUrl)) {
            return false;
        }
        Uri base = Uri.parse(initialUrl);
        Uri cand = Uri.parse(candidateUrl);
        String baseHost = normalizeHost(base.getHost());
        String candHost = normalizeHost(cand.getHost());
        if (baseHost == null || candHost == null || !baseHost.equalsIgnoreCase(candHost)) {
            return false;
        }
        int basePort = base.getPort() != -1 ? base.getPort() : 443;
        int candPort = cand.getPort() != -1 ? cand.getPort() : 443;
        return basePort == candPort;
    }

    /** Returns true when {@code authHost} matches the pinned host name from {@code initialUrl}. */
    public static boolean isSameHostName(String initialUrl, String authHost) {
        if (!isAllowedWebUiUrl(initialUrl) || authHost == null || authHost.isEmpty()) {
            return false;
        }
        String baseHost = normalizeHost(Uri.parse(initialUrl).getHost());
        String candHost = normalizeHost(authHost);
        return baseHost != null && candHost != null && baseHost.equalsIgnoreCase(candHost);
    }

    private static String normalizeHost(String host) {
        if (host == null || host.isEmpty()) {
            return null;
        }
        if (host.startsWith("[") && host.endsWith("]") && host.length() > 2) {
            return host.substring(1, host.length() - 1);
        }
        return host;
    }

    private static byte[] sha256(byte[] data) {
        try {
            return MessageDigest.getInstance("SHA-256").digest(data);
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException("SHA-256 unavailable", e);
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        UiHelper.setLocale(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_host_webui);

        initialUrl = getIntent().getStringExtra(EXTRA_URL);
        if (!isAllowedWebUiUrl(initialUrl)) {
            Toast.makeText(this, R.string.webui_unavailable, Toast.LENGTH_SHORT).show();
            finish();
            return;
        }
        pinnedCertSha256 = sha256FingerprintFromDer(getIntent().getByteArrayExtra(EXTRA_SERVER_CERT_DER));

        titleView = findViewById(R.id.webui_title);
        TextView subtitleView = findViewById(R.id.webui_subtitle);
        progressBar = findViewById(R.id.webui_progress);
        webView = findViewById(R.id.webui_webview);

        String hostTitle = getIntent().getStringExtra(EXTRA_TITLE);
        titleView.setText(hostTitle != null && !hostTitle.isEmpty()
                ? hostTitle : getString(R.string.host_administration_menu));
        subtitleView.setText(initialUrl);

        findViewById(R.id.webui_back).setOnClickListener(v -> {
            if (webView.canGoBack()) {
                webView.goBack();
            } else {
                finish();
            }
        });
        findViewById(R.id.webui_refresh).setOnClickListener(v -> {
            if (pinnedCertSha256 == null) {
                showCertRejectedDialog();
                return;
            }
            certMismatchAlertShown = false;
            webView.reload();
        });
        findViewById(R.id.webui_open_browser).setOnClickListener(v -> openInExternalBrowser());

        // Fail closed BEFORE loading any network resource when no paired host certificate pin is present.
        if (pinnedCertSha256 == null) {
            LimeLog.warning("HostWebUiActivity: refusing unpinned WebUI load (missing paired serverCert)");
            showCertRejectedDialog();
            UiHelper.notifyNewRootView(this);
            return;
        }

        WebSettings settings = webView.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setUseWideViewPort(true);
        settings.setLoadWithOverviewMode(true);
        settings.setBuiltInZoomControls(true);
        settings.setDisplayZoomControls(false);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);

        webView.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, android.webkit.WebResourceRequest request) {
                Uri target = request != null ? request.getUrl() : null;
                if (target == null) {
                    return true;
                }
                String targetUrl = target.toString();
                if (isSameHostOrigin(initialUrl, targetUrl)) {
                    return false;
                }
                if (isAllowedWebUiUrl(targetUrl)) {
                    openUrlInExternalBrowser(targetUrl);
                }
                return true;
            }

            @Override
            public void onReceivedSslError(WebView view, SslErrorHandler handler, SslError error) {
                SslCertificate cert = error != null ? error.getCertificate() : null;
                String errorUrl = error != null ? error.getUrl() : null;
                boolean allowed = handlePinnedSslError(initialUrl, errorUrl, pinnedCertSha256, cert, handler);
                if (!allowed) {
                    LimeLog.warning("HostWebUiActivity: rejected unpinned/mismatched/cross-origin TLS certificate for "
                            + (errorUrl != null ? errorUrl : initialUrl));
                    if (isSameHostOrigin(initialUrl, errorUrl)) {
                        showCertRejectedDialog();
                    }
                }
            }

            @Override
            public void onReceivedHttpAuthRequest(WebView view, HttpAuthHandler handler,
                                                  String host, String realm) {
                if (!isSameHostName(initialUrl, host)) {
                    LimeLog.warning("HostWebUiActivity: rejected cross-host HTTP auth request from " + host);
                    handler.cancel();
                    return;
                }
                promptHttpAuth(handler, host, realm);
            }

            @Override
            public void onPageStarted(WebView view, String url, Bitmap favicon) {
                progressBar.setVisibility(View.VISIBLE);
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                progressBar.setVisibility(View.GONE);
            }
        });

        webView.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onProgressChanged(WebView view, int newProgress) {
                progressBar.setProgress(newProgress);
            }

            @Override
            public void onReceivedTitle(WebView view, String title) {
                if (title != null && !title.isEmpty()) {
                    titleView.setText(title);
                }
            }
        });

        if (savedInstanceState != null) {
            webView.restoreState(savedInstanceState);
        } else {
            webView.loadUrl(initialUrl);
        }
        UiHelper.notifyNewRootView(this);
    }

    private void showCertRejectedDialog() {
        if (isFinishing() || isDestroyed() || certMismatchAlertShown) {
            return;
        }
        certMismatchAlertShown = true;
        int msgRes = pinnedCertSha256 == null
                ? R.string.webui_ssl_no_pinned_cert
                : R.string.webui_ssl_mismatch_blocked;
        new NavigationDialogBuilder(this)
                .setTitle(R.string.webui_ssl_blocked_title)
                .setMessage(msgRes)
                .setPositiveButton(android.R.string.ok, (d, w) -> finish())
                .setNeutralButton(R.string.webui_open_in_browser, (d, w) -> openInExternalBrowser())
                .show();
    }

    private void promptHttpAuth(HttpAuthHandler handler, String host, String realm) {
        if (isFinishing() || isDestroyed()) {
            handler.cancel();
            return;
        }
        int pad = Math.round(16 * getResources().getDisplayMetrics().density);
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(pad, pad, pad, 0);

        EditText userEdit = new EditText(this);
        userEdit.setHint(R.string.webui_auth_user_hint);
        userEdit.setInputType(InputType.TYPE_CLASS_TEXT);
        box.addView(userEdit);

        EditText passEdit = new EditText(this);
        passEdit.setHint(R.string.webui_auth_pass_hint);
        passEdit.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        box.addView(passEdit);

        new NavigationDialogBuilder(this)
                .setTitle(getString(R.string.webui_auth_title, host != null ? host : ""))
                .setView(box)
                .setPositiveButton(android.R.string.ok, (d, w) ->
                        handler.proceed(userEdit.getText().toString(), passEdit.getText().toString()))
                .setNegativeButton(android.R.string.cancel, (d, w) -> handler.cancel())
                .setOnCancelListener(d -> handler.cancel())
                .show();
    }

    private void openInExternalBrowser() {
        String url = (webView != null && webView.getUrl() != null && isAllowedWebUiUrl(webView.getUrl()))
                ? webView.getUrl() : initialUrl;
        openUrlInExternalBrowser(url);
    }

    private void openUrlInExternalBrowser(String url) {
        if (url == null || !isAllowedWebUiUrl(url)) {
            return;
        }
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
        } catch (ActivityNotFoundException | SecurityException e) {
            Toast.makeText(this, R.string.host_administration_no_browser, Toast.LENGTH_LONG).show();
        }
    }

    @Override
    protected void onSaveInstanceState(Bundle outState) {
        super.onSaveInstanceState(outState);
        if (webView != null) {
            webView.saveState(outState);
        }
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        if (keyCode == KeyEvent.KEYCODE_BACK && webView != null && webView.canGoBack()) {
            webView.goBack();
            return true;
        }
        return super.onKeyDown(keyCode, event);
    }

    @Override
    protected void onDestroy() {
        if (webView != null) {
            if (webView.getParent() instanceof ViewGroup) {
                ((ViewGroup) webView.getParent()).removeView(webView);
            }
            webView.stopLoading();
            webView.destroy();
            webView = null;
        }
        super.onDestroy();
    }
}
