package com.bukutsu.glaciereq.dev

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/**
 * Update checking against GitHub releases, mirroring the original app's
 * launch check: silent when current or offline, announced when a newer
 * release exists. Downloading opens the release page (the system browser
 * handles the APK); silent self-install is not attempted because release
 * APKs are signed differently from these debug builds.
 */
internal data class AvailableUpdate(val version: String, val releaseUrl: String)

internal object UpdateChecker {
    private const val LATEST_RELEASE_URL =
        "https://api.github.com/repos/Bukutsu/glacier-eq/releases/latest"

    /** Returns the newer release, or null when current. Throws on network/parse failure. */
    suspend fun check(): AvailableUpdate? = withContext(Dispatchers.IO) {
        val connection = URL(LATEST_RELEASE_URL).openConnection() as HttpURLConnection
        connection.connectTimeout = 10000
        connection.readTimeout = 15000
        connection.setRequestProperty("Accept", "application/vnd.github+json")
        try {
            check(connection.responseCode in 200..299) { "HTTP ${connection.responseCode}" }
            val release = JSONObject(connection.inputStream.bufferedReader().readText())
            val tag = release.getString("tag_name")
            val version = tag.removePrefix("v").trim()
            if (!isNewer(version, BuildConfig.VERSION_NAME)) {
                null
            } else {
                AvailableUpdate(version, release.getString("html_url"))
            }
        } finally {
            connection.disconnect()
        }
    }

    internal fun versionTuple(version: String): List<Int> =
        version.split('.', '-', '+').mapNotNull { part ->
            part.takeWhile { it.isDigit() }.toIntOrNull()
        }

    internal fun isNewer(candidate: String, current: String): Boolean {
        val a = versionTuple(candidate)
        val b = versionTuple(current)
        if (a.isEmpty() || b.isEmpty()) return false
        val n = maxOf(a.size, b.size)
        for (i in 0 until n) {
            val x = a.getOrElse(i) { 0 }
            val y = b.getOrElse(i) { 0 }
            if (x != y) return x > y
        }
        return false
    }
}
