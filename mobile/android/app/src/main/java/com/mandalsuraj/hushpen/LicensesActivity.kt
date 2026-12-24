package com.mandalsuraj.hushpen

import android.content.Context
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import com.mandalsuraj.hushpen.ui.HushpenTheme
import com.mandalsuraj.hushpen.ui.PlainScreen
import com.mandalsuraj.hushpen.ui.fillScreen

class LicensesActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        fillScreen()
        super.onCreate(savedInstanceState)
        setContent {
            HushpenTheme {
                val context = LocalContext.current
                val licenses = remember(context) { licensesView(context) }
                DisposableEffect(licenses) { onDispose { licenses.destroy() } }
                PlainScreen("Open-Source Licenses", onBack = ::finish) { AndroidView(factory = { licenses }, modifier = Modifier.fillMaxSize().navigationBarsPadding()) }
            }
        }
    }
}

/** Only the bundled notice loads: no scripts, network, or other local files. */
private fun licensesView(context: Context) = WebView(context).apply {
    settings.javaScriptEnabled = false
    settings.allowFileAccess = false
    settings.allowContentAccess = false
    settings.blockNetworkLoads = true
    if (Build.VERSION.SDK_INT >= 33) settings.isAlgorithmicDarkeningAllowed = true
    // The page's own color shows until the text is there, so Dark never flashes white.
    setBackgroundColor(Color.TRANSPARENT)
    // The same fade at the edges as on the app's own pages.
    isVerticalFadingEdgeEnabled = true
    setFadingEdgeLength((20 * resources.displayMetrics.density).toInt())
    webViewClient = object : WebViewClient() {
        override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean =
            request?.url?.toString()?.startsWith("file:///android_asset/") != true
    }
    loadUrl("file:///android_asset/THIRD-PARTY-NOTICES.html")
}
