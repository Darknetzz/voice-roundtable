package org.roste.roundtable

import okhttp3.OkHttpClient
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.Base64
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager

fun fingerprint(certificate: ByteArray): String =
    Base64.getUrlEncoder().withoutPadding().encodeToString(MessageDigest.getInstance("SHA-256").digest(certificate))

/**
 * Trusts one certificate: the one whose fingerprint the pairing code held. The computer makes its
 * own, so no authority knows it, and its name says nothing.
 */
@Suppress("CustomX509TrustManager") // It trusts less than the phone's own, not more.
class Pinned(private val key: String) : X509TrustManager {
    override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
        if (chain.isEmpty() || fingerprint(chain[0].encoded) != key) throw CertificateException("not the computer paired with")
    }

    override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) = throw CertificateException()

    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
}

/** A client that talks to the computer with this certificate, and to nobody else. */
@Suppress("BadHostnameVerifier") // The certificate itself is checked, whatever address it is reached at.
fun clientFor(key: String): OkHttpClient {
    val pinned = Pinned(key)
    val tls = SSLContext.getInstance("TLS").apply { init(null, arrayOf(pinned), null) }
    return OkHttpClient.Builder()
        .sslSocketFactory(tls.socketFactory, pinned)
        .hostnameVerifier { _, _ -> true }
        .followRedirects(false)
        .connectTimeout(4, TimeUnit.SECONDS)
        .callTimeout(10, TimeUnit.SECONDS) // Until it is open, no longer.
        .pingInterval(8, TimeUnit.SECONDS)
        .build()
}
