package com.mandalsuraj.hushpen

import android.Manifest
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.inputmethod.InputMethodManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.dropUnlessResumed
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import com.mandalsuraj.hushpen.download.DownloadService
import com.mandalsuraj.hushpen.screens.DictionaryScreen
import com.mandalsuraj.hushpen.screens.DictionaryViewModel
import com.mandalsuraj.hushpen.screens.HomeScreen
import com.mandalsuraj.hushpen.screens.HomeViewModel
import com.mandalsuraj.hushpen.screens.KeyboardSettingsScreen
import com.mandalsuraj.hushpen.screens.RepositoryHome
import com.mandalsuraj.hushpen.screens.ModelsScreen
import com.mandalsuraj.hushpen.screens.ModelsViewModel
import com.mandalsuraj.hushpen.screens.OnboardingViewModel
import com.mandalsuraj.hushpen.screens.OnlineScreen
import com.mandalsuraj.hushpen.screens.ReadAloudScreen
import com.mandalsuraj.hushpen.screens.PresetsScreen
import com.mandalsuraj.hushpen.screens.RemoteScreen
import com.mandalsuraj.hushpen.screens.HistoryScreen
import com.mandalsuraj.hushpen.screens.HistoryViewModel
import com.mandalsuraj.hushpen.screens.RepositoryHistory
import com.mandalsuraj.hushpen.screens.RepositoryStorage
import com.mandalsuraj.hushpen.screens.RepositorySummary
import com.mandalsuraj.hushpen.screens.StorageScreen
import com.mandalsuraj.hushpen.screens.StorageViewModel
import com.mandalsuraj.hushpen.screens.Screen
import com.mandalsuraj.hushpen.screens.SettingsScreen
import com.mandalsuraj.hushpen.screens.SettingsViewModel
import com.mandalsuraj.hushpen.ui.AdaptiveFrame
import com.mandalsuraj.hushpen.ui.HushpenTheme
import com.mandalsuraj.hushpen.ui.RailItem
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private val app get() = application as PhoneApplication
    private val repository get() = app.repository
    private var pending by mutableStateOf<Screen?>(null)
    private val onboarding: OnboardingViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) handle(intent)
        setContent {
            HushpenTheme {
                val nav = rememberNavController()
                val entry by nav.currentBackStackEntryAsState()
                val current = entry?.destination?.route?.let { route -> Screen.entries.firstOrNull { it.name == route } }
                val ready = entry != null
                LaunchedEffect(pending, ready) {
                    if (!ready) return@LaunchedEffect
                    pending?.let(nav::open)
                    pending = null
                }
                AdaptiveFrame(
                    rail = Screen.TopLevel.map { screen ->
                        RailItem(screen.railLabel, screen.railIcon, current?.parent == screen) { nav.open(screen) }
                    },
                ) {
                    Routes(nav)
                }
            }
        }
    }

    @Composable
    private fun Routes(nav: NavHostController) {
        val microphone = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { refreshSetup() }
        val notifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { }
        val beforeDownload = {
            if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
        val open: (Screen) -> Unit = { nav.open(it) }
        NavHost(nav, startDestination = Screen.Home.name) {
            composable(Screen.Home.name) {
                val models = viewModel { ModelsViewModel(repository, app.downloads) }
                val home = viewModel { HomeViewModel(RepositoryHome(repository)) }
                LifecycleResumeEffect(models) {
                    models.refresh()
                    home.refresh()
                    onPauseOrDispose { }
                }
                HomeScreen(
                    onboarding,
                    home,
                    models,
                    onMicrophone = { microphone.launch(Manifest.permission.RECORD_AUDIO) },
                    onKeyboardSettings = { runCatching { startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)) } },
                    onKeyboardPicker = { getSystemService(InputMethodManager::class.java).showInputMethodPicker() },
                    beforeDownload = beforeDownload,
                    onOpen = open,
                )
            }
            composable(Screen.Models.name) {
                val models = viewModel { ModelsViewModel(repository, app.downloads) }
                val settings = viewModel { SettingsViewModel(repository) }
                LifecycleResumeEffect(models) {
                    models.refresh()
                    onPauseOrDispose { }
                }
                ModelsScreen(models, settings, beforeDownload, onBack = nav.back())
            }
            composable(Screen.Settings.name) {
                val settings = viewModel { SettingsViewModel(repository, RepositorySummary(repository)) }
                LifecycleResumeEffect(settings) {
                    settings.refresh()
                    onPauseOrDispose { }
                }
                SettingsScreen(
                    settings,
                    onOpen = open,
                    onLicenses = { startActivity(Intent(this@MainActivity, LicensesActivity::class.java)) },
                    onBack = nav.back(),
                )
            }
            composable(Screen.Dictionary.name) {
                DictionaryScreen(viewModel { DictionaryViewModel(repository) }, onBack = nav.back())
            }
            composable(Screen.Storage.name) {
                val storage = viewModel { StorageViewModel(RepositoryStorage(repository)) }
                LifecycleResumeEffect(storage) {
                    storage.refresh()
                    onPauseOrDispose { }
                }
                StorageScreen(storage, onBack = nav.back())
            }
            composable(Screen.History.name) {
                val history = viewModel { HistoryViewModel(RepositoryHistory(repository)) }
                LifecycleResumeEffect(history) {
                    history.refresh()
                    onPauseOrDispose { }
                }
                HistoryScreen(history, onBack = nav.back())
            }
            composable(Screen.Keyboard.name) { KeyboardSettingsScreen(repository, onBack = nav.back()) }
            composable(Screen.Presets.name) { PresetsScreen(repository, onBack = nav.back()) }
            composable(Screen.Online.name) { OnlineScreen(repository, onBack = nav.back()) }
            composable(Screen.Remote.name) { RemoteScreen(repository, onBack = nav.back()) }
            composable(Screen.ReadAloud.name) { ReadAloudScreen(repository, onBack = nav.back()) }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    private fun handle(intent: Intent?) {
        when (intent?.action) {
            DownloadService.OPEN_MODELS -> pending = Screen.Models
            OPEN_KEYBOARD_SETTINGS -> pending = Screen.Keyboard
        }
    }

    override fun onResume() {
        super.onResume()
        repository.setActivityVisible(true)
        refreshSetup()
        lifecycleScope.launch(Dispatchers.Default) {
            try {
                repository.initialize()
            } catch (problem: Exception) {
                android.util.Log.e("Hushpen", "Could not initialize phone models", problem)
            }
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) refreshSetup()
    }

    override fun onStop() {
        repository.setActivityVisible(false)
        super.onStop()
    }

    private fun refreshSetup() {
        val inputMethods = getSystemService(InputMethodManager::class.java)
        val ownId = ComponentName(this, "com.mandalsuraj.hushpen.ime.HushpenInputMethod")
        val enabled = inputMethods.enabledInputMethodList.any { ComponentName(it.packageName, it.serviceName) == ownId }
        val selected = Settings.Secure.getString(contentResolver, Settings.Secure.DEFAULT_INPUT_METHOD)
            ?.let(ComponentName::unflattenFromString) == ownId
        onboarding.update(checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED, enabled, selected)
    }

    companion object {
        const val OPEN_KEYBOARD_SETTINGS = "com.mandalsuraj.hushpen.OPEN_KEYBOARD_SETTINGS"
    }
}

@Composable
fun NavHostController.back(): () -> Unit = dropUnlessResumed { if (previousBackStackEntry != null) popBackStack() }

fun NavHostController.open(screen: Screen) {
    val route = screen.name
    if (currentDestination?.route == route) return
    if (popBackStack(route, inclusive = false)) return
    navigate(route) {
        launchSingleTop = true
        if (screen in Screen.TopLevel) popUpTo(graph.findStartDestination().id)
    }
}
