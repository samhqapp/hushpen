package com.mandalsuraj.hushpen

import android.Manifest
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.provider.Settings
import android.view.RoundedCorner
import android.view.inputmethod.InputMethodManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.AnimatedContentTransitionScope.SlideDirection
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.VisibilityThreshold
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.compose.dropUnlessResumed
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import androidx.navigation.NavBackStackEntry
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navigation
import com.mandalsuraj.hushpen.download.DownloadService
import com.mandalsuraj.hushpen.notes.RecordingService
import com.mandalsuraj.hushpen.screens.CloneScreen
import com.mandalsuraj.hushpen.screens.CloneViewModel
import com.mandalsuraj.hushpen.screens.DictationScreen
import com.mandalsuraj.hushpen.screens.DictionaryScreen
import com.mandalsuraj.hushpen.screens.DictionaryViewModel
import com.mandalsuraj.hushpen.screens.EntryScreen
import com.mandalsuraj.hushpen.screens.HistoryScreen
import com.mandalsuraj.hushpen.screens.HistoryViewModel
import com.mandalsuraj.hushpen.screens.HomeScreen
import com.mandalsuraj.hushpen.screens.HomeViewModel
import com.mandalsuraj.hushpen.screens.KeyboardSettingsScreen
import com.mandalsuraj.hushpen.screens.LanguageScreen
import com.mandalsuraj.hushpen.screens.ModelsScreen
import com.mandalsuraj.hushpen.screens.ModelsViewModel
import com.mandalsuraj.hushpen.screens.NoteScreen
import com.mandalsuraj.hushpen.screens.NotesScreen
import com.mandalsuraj.hushpen.screens.NotesViewModel
import com.mandalsuraj.hushpen.screens.OnboardingViewModel
import com.mandalsuraj.hushpen.screens.OnlineScreen
import com.mandalsuraj.hushpen.screens.PresetsScreen
import com.mandalsuraj.hushpen.screens.ReadAloudScreen
import com.mandalsuraj.hushpen.screens.RemoteScreen
import com.mandalsuraj.hushpen.screens.RepositoryClone
import com.mandalsuraj.hushpen.screens.RepositoryHistory
import com.mandalsuraj.hushpen.screens.RepositoryHome
import com.mandalsuraj.hushpen.screens.RepositoryNotes
import com.mandalsuraj.hushpen.screens.RepositoryStorage
import com.mandalsuraj.hushpen.screens.Screen
import com.mandalsuraj.hushpen.screens.SettingsScreen
import com.mandalsuraj.hushpen.screens.SettingsViewModel
import com.mandalsuraj.hushpen.screens.SetupActions
import com.mandalsuraj.hushpen.screens.StatsScreen
import com.mandalsuraj.hushpen.screens.StorageScreen
import com.mandalsuraj.hushpen.screens.StorageViewModel
import com.mandalsuraj.hushpen.screens.Tab
import com.mandalsuraj.hushpen.screens.WelcomeScreen
import com.mandalsuraj.hushpen.screens.rememberVoiceDownloads
import com.mandalsuraj.hushpen.ui.AppFrame
import com.mandalsuraj.hushpen.ui.HushpenTheme
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.LocalRoom
import com.mandalsuraj.hushpen.ui.Room
import com.mandalsuraj.hushpen.ui.SplitView
import com.mandalsuraj.hushpen.ui.TabItem
import com.mandalsuraj.hushpen.ui.fillScreen
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/** The iPhone app's shell: tabs with a stack of pages each, and on a tablet a list beside its page. */
class MainActivity : ComponentActivity() {
    private val app get() = application as PhoneApplication
    private val repository get() = app.repository
    private var pending by mutableStateOf<Screen?>(null)
    private var welcome by mutableStateOf(false)
    private val onboarding: OnboardingViewModel by viewModels()
    private val home by shared { HomeViewModel(RepositoryHome(repository)) }
    private val models by shared { ModelsViewModel(repository, app.downloads) }
    private val settings by shared { SettingsViewModel(repository) }
    private val history by shared { HistoryViewModel(RepositoryHistory(repository)) }
    private val notes by shared { NotesViewModel(RepositoryNotes(repository, app.notes)) }
    private val storage by shared { StorageViewModel(RepositoryStorage(repository)) }
    private val dictionary by shared { DictionaryViewModel(repository) }

    private inline fun <reified T : ViewModel> shared(crossinline create: () -> T) = viewModels<T> { viewModelFactory { initializer { create() } } }

    override fun onCreate(savedInstanceState: Bundle?) {
        fillScreen()
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) handle(intent)
        refreshSetup()
        if (onboarding.state.value.complete && savedInstanceState == null) repository.welcomed = true
        // Someone who comes from another part of Android wants that page, not the first steps.
        welcome = savedInstanceState?.getBoolean(WELCOME) ?: (!repository.welcomed && pending == null)
        setContent { HushpenTheme { if (welcome) Welcome() else Shell() } }
    }

    @Composable
    private fun Welcome() {
        LifecycleResumeEffect(Unit) {
            models.refresh()
            onPauseOrDispose { }
        }
        WelcomeScreen(onboarding, models, setupActions()) {
            repository.welcomed = true
            welcome = false
        }
    }

    @Composable
    private fun Shell() {
        val nav = rememberNavController()
        val entry by nav.currentBackStackEntryAsState()
        val (tab, screen) = entry.place()
        val changes by repository.historyChanges.collectAsStateWithLifecycle()
        LaunchedEffect(changes) {
            if (changes > 0 && tab != Tab.History && history.state.value.loaded) history.refresh()
        }
        val actions = setupActions()
        LifecycleResumeEffect(tab, screen, changes) {
            refresh(tab, screen)
            onPauseOrDispose { }
        }
        LaunchedEffect(pending, entry != null) {
            val asked = pending
            if (entry == null || asked == null) return@LaunchedEffect
            val home = if (asked == Screen.Notes) Tab.Notes else Tab.Settings
            if (tab != home) nav.choose(home)
            nav.open(home, asked)
            pending = null
        }
        AppFrame(Tab.entries.map { TabItem(it.root.title, it.icon, it.line, it == tab) { nav.choose(it) } }, tabBar = !screen.hidesTabs) {
            val split = LocalRoom.current == Room.Split
            val list: (@Composable () -> Unit)? = when {
                !split -> null
                tab == Tab.Settings -> ({ SettingsList(nav, actions, nav.row(screen).takeIf { it.depth > 0 } ?: Screen.Keyboard) })
                tab == Tab.Notes -> ({ NotesList(nav, actions, entry?.arguments?.getString("id") ?: newestNote()) })
                tab == Tab.History -> ({ HistoryScreen(history, entry?.arguments?.getString("id") ?: newest(), keyboardStep(actions)) { nav.open(Tab.History, Screen.Entry, it.id) } })
                else -> null
            }
            SplitView(list) { Routes(nav, actions) }
        }
    }

    /** Reads again what the open page shows, each time it comes to the front and each time the history changes. */
    private fun refresh(tab: Tab, screen: Screen) {
        // Android may restore Settings or History after killing a recording in the background.
        if (notes.all.value == null || tab == Tab.Notes || screen == Screen.Home) notes.refresh()
        when (tab) {
            Tab.Home, Tab.Stats -> home.refresh()
            Tab.Notes -> Unit
            Tab.History -> history.refresh()
            Tab.Settings -> settings.refresh()
        }
        when (screen) {
            Screen.Home -> models.refresh()
            Screen.Models -> models.refresh()
            Screen.Storage -> storage.refresh()
            else -> Unit
        }
    }

    @Composable
    private fun setupActions(): SetupActions {
        val asked = remember { longArrayOf(0) }
        val next = remember { arrayOfNulls<() -> Unit>(1) }
        val permissions = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { answers ->
            refreshSetup()
            val start = next[0]
            next[0] = null
            if (allowed(Manifest.permission.RECORD_AUDIO)) start?.invoke()
            // After two refusals Android says no at once and shows nothing, so the app's own page in Settings opens.
            else if (Manifest.permission.RECORD_AUDIO in answers && SystemClock.elapsedRealtime() - asked[0] < 400) {
                runCatching { startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null))) }
            }
        }
        return remember {
            fun ask(wanted: List<String>) {
                asked[0] = SystemClock.elapsedRealtime()
                permissions.launch(wanted.toTypedArray())
            }
            fun notices() = if (Build.VERSION.SDK_INT >= 33 && !allowed(Manifest.permission.POST_NOTIFICATIONS)) listOf(Manifest.permission.POST_NOTIFICATIONS) else emptyList()
            SetupActions(
                allowMicrophone = { ask(listOf(Manifest.permission.RECORD_AUDIO)) },
                turnOnKeyboard = { runCatching { startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)) } },
                pickKeyboard = { getSystemService(InputMethodManager::class.java).showInputMethodPicker() },
                beforeDownload = { notices().takeIf { it.isNotEmpty() }?.let(::ask) },
                beforeRecording = { start ->
                    val wanted = listOf(Manifest.permission.RECORD_AUDIO).filterNot(::allowed) + notices()
                    if (wanted.isEmpty()) start() else {
                        next[0] = start
                        ask(wanted)
                    }
                },
            )
        }
    }

    private fun allowed(permission: String) = checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

    /** Every tab can hold every page, so a page opens on top of the one that asked for it. */
    @Composable
    private fun Routes(nav: NavHostController, actions: SetupActions) {
        val pane = LocalPageFrame.current.pane
        // 1 when a page opens on top of the shown one, -1 on the way back, 0 when the page is simply another one.
        fun AnimatedContentTransitionScope<NavBackStackEntry>.step(): Int {
            val (from, old) = initialState.place()
            val (to, new) = targetState.place()
            // Beside a list the tab's own page counts as the first detail page.
            fun level(screen: Screen) = if (pane) maxOf(screen.depth, 1) else screen.depth
            val chosen = pane && new.depth > 1 && nav.row(new) == new // A tap in the list changes the page and slides nothing.
            return if (from == to && !chosen) level(new).compareTo(level(old)) else 0
        }
        // A tap takes the page off the stack before it moves. While a finger pulls it back, it is still on the stack.
        fun <T> AnimatedContentTransitionScope<NavBackStackEntry>.back(threshold: T?): FiniteAnimationSpec<T> {
            val below = targetState.id
            val held = { nav.currentBackStackEntry?.id != below }
            return if (held()) tween(PULL_MS, easing = Pull(held)) else spring(1f, STIFFNESS, threshold)
        }
        NavHost(
            nav, startDestination = Tab.Home.name, Modifier.fillMaxSize().background(Color.Black),
            enterTransition = { if (step() > 0) slideIntoContainer(SlideDirection.Start, Move) else EnterTransition.None },
            exitTransition = { if (step() > 0) slideOutOfContainer(SlideDirection.Start, Move) { it * 3 / 10 } + fadeOut(spring(1f, STIFFNESS), DIMMED) else ExitTransition.None },
            popEnterTransition = { if (step() < 0) slideIntoContainer(SlideDirection.End, back(IntOffset.VisibilityThreshold)) { it * 3 / 10 } + fadeIn(back(null), DIMMED) else EnterTransition.None },
            popExitTransition = { if (step() < 0) slideOutOfContainer(SlideDirection.End, back(IntOffset.VisibilityThreshold)) else ExitTransition.None },
        ) {
            Tab.entries.forEach { tab ->
                navigation(startDestination = route(tab, tab.root), route = tab.name) {
                    Screen.entries.forEach { screen ->
                        composable(route(tab, screen, if (screen.hasId) "{id}" else null)) { entry ->
                            Moving {
                                val frame = LocalPageFrame.current
                                CompositionLocalProvider(LocalPageFrame provides if (screen.hidesTabs) frame.copy(bottom = 0.dp) else frame) {
                                    Page(nav, actions, tab, screen, entry.arguments?.getString("id"))
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /** A page on its way has the round corners of the screen, as on an iPhone. */
    @Composable
    private fun AnimatedVisibilityScope.Moving(page: @Composable () -> Unit) {
        val insets = LocalView.current.rootWindowInsets
        val corner = if (Build.VERSION.SDK_INT < 31 || LocalPageFrame.current.pane) 0 else insets?.getRoundedCorner(RoundedCorner.POSITION_TOP_LEFT)?.radius ?: 0
        val shape = remember(corner) { RoundedCornerShape(corner.toFloat()) }
        Box(Modifier.fillMaxSize().graphicsLayer {
            clip = corner > 0 && transition.isRunning
            this.shape = shape
        }) { page() }
    }

    @Composable
    private fun Page(nav: NavHostController, actions: SetupActions, tab: Tab, screen: Screen, id: String?) {
        val pane = LocalPageFrame.current.pane
        val back = dropUnlessResumed { nav.popBackStack() }
        // The first page beside a list has nothing to go back to. On its way out a page is no longer on the stack, so this is asked once.
        val first = remember { nav.row(screen) == screen }
        val onBack = back.takeIf { !pane || !first }
        val open: (Screen) -> Unit = { nav.navigate(route(tab, it)) { launchSingleTop = true } }
        when (screen) {
            Screen.Home -> {
                val openOne: (Screen, String) -> Unit = { page, one -> nav.navigate(route(tab, page, one)) { launchSingleTop = true } }
                HomeScreen(onboarding, home, models, notes, settings, actions, open, nav::choose, { openOne(Screen.Entry, it.id) }) { openOne(Screen.Note, it.id) }
            }
            Screen.Notes -> if (pane) NewestNote(nav, actions) else NotesList(nav, actions, open = null)
            Screen.Note -> Note(nav, actions, id.orEmpty(), onBack)
            Screen.History -> if (pane) Newest(nav) else HistoryScreen(history, open = null, keyboardStep(actions)) { nav.open(tab, Screen.Entry, it.id) }
            Screen.Stats -> {
                val prefs by settings.historyPrefs.collectAsStateWithLifecycle()
                StatsScreen(home, prefs.typingSpeed)
            }
            Screen.Settings -> if (pane) KeyboardSettingsScreen(settings, { open(Screen.Language) }, onBack = null) else SettingsList(nav, actions, open = null)
            Screen.Entry -> Entry(nav, id.orEmpty(), onBack)
            Screen.Models -> ModelsScreen(models, settings, actions.beforeDownload, onBack)
            Screen.Keyboard -> KeyboardSettingsScreen(settings, { open(Screen.Language) }, onBack)
            Screen.Dictation -> DictationScreen(settings, { open(Screen.Language) }, onBack)
            Screen.Language -> LanguageScreen(settings, onBack)
            Screen.ReadAloud -> ReadAloudScreen(repository, app.downloads, actions.beforeDownload, { open(Screen.CloneVoice) }, onBack)
            // Not shared by the activity: it ends with its page, and its recordings with it.
            Screen.CloneVoice -> CloneScreen(
                viewModel { CloneViewModel(RepositoryClone(app, repository, app.background)) },
                rememberVoiceDownloads(repository, app.downloads, actions.beforeDownload), actions.beforeRecording, onBack,
            )
            Screen.Online -> OnlineScreen(repository, onBack)
            Screen.Remote -> RemoteScreen(repository, onBack)
            Screen.Presets -> PresetsScreen(repository, onBack)
            Screen.Dictionary -> DictionaryScreen(dictionary, onBack)
            Screen.Storage -> StorageScreen(storage, onBack)
        }
    }

    @Composable
    private fun SettingsList(nav: NavHostController, actions: SetupActions, open: Screen?) =
        SettingsScreen(settings, onboarding, actions, open, { nav.open(Tab.Settings, it) }) { startActivity(Intent(this, LicensesActivity::class.java)) }

    @Composable
    private fun newest() = history.state.collectAsStateWithLifecycle().value.items.firstOrNull()?.id

    /** Beside the list the newest dictation is open until another one is chosen. The list itself says when there is none. */
    @Composable
    private fun Newest(nav: NavHostController) {
        val id = newest()
        if (id == null) Box(Modifier.fillMaxSize().background(LocalIos.current.page)) else Entry(nav, id, onBack = null)
    }

    @Composable
    private fun Entry(nav: NavHostController, id: String, onBack: (() -> Unit)?) {
        val catalog by models.models.collectAsStateWithLifecycle()
        EntryScreen(history, id, catalog, onBack) { if (nav.currentBackStackEntry.place().second == Screen.Entry) nav.popBackStack() }
    }

    @Composable
    private fun NotesList(nav: NavHostController, actions: SetupActions, open: String?) = NotesScreen(notes, models, open, actions) { nav.open(Tab.Notes, Screen.Note, it.id) }

    /** What still keeps a new user from the first dictation, or null once the keyboard is chosen. */
    @Composable
    private fun keyboardStep(actions: SetupActions): Pair<String, () -> Unit>? {
        val setup by onboarding.state.collectAsStateWithLifecycle()
        return if (!setup.keyboardEnabled) "Turn On the Keyboard" to actions.turnOnKeyboard else if (!setup.keyboardSelected) "Switch to Hushpen" to actions.pickKeyboard else null
    }

    @Composable
    private fun newestNote() = notes.state.collectAsStateWithLifecycle().value.notes.firstOrNull()?.id

    @Composable
    private fun NewestNote(nav: NavHostController, actions: SetupActions) {
        val id = newestNote()
        if (id == null) Box(Modifier.fillMaxSize().background(LocalIos.current.page)) else Note(nav, actions, id, onBack = null)
    }

    @Composable
    private fun Note(nav: NavHostController, actions: SetupActions, id: String, onBack: (() -> Unit)?) =
        NoteScreen(notes, models, id, actions, { nav.navigate(route(nav.currentBackStackEntry.place().first, Screen.Models)) { launchSingleTop = true } }, onBack) { if (nav.currentBackStackEntry.place().second == Screen.Note) nav.popBackStack() }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    private fun handle(intent: Intent?) {
        // Android's text-to-speech settings open the voices by this name, some without an action.
        if (intent?.component?.className == VOICE_SETTINGS) {
            pending = Screen.ReadAloud
            return
        }
        when (intent?.action) {
            DownloadService.OPEN_MODELS -> pending = Screen.Models
            OPEN_KEYBOARD_SETTINGS -> pending = Screen.Keyboard
            OPEN_READ_ALOUD -> pending = Screen.ReadAloud
            RecordingService.OPEN_NOTES -> pending = Screen.Notes
        }
    }

    override fun onResume() {
        super.onResume()
        repository.setActivityVisible(true)
        refreshSetup()
        lifecycleScope.launch(Dispatchers.Default) {
            try {
                repository.initialize()
                repository.pruneHistory()
            } catch (problem: Exception) {
                android.util.Log.e("Hushpen", "Could not initialize phone models", problem)
            }
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) refreshSetup()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean(WELCOME, welcome)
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
        onboarding.update(allowed(Manifest.permission.RECORD_AUDIO), enabled, selected)
    }

    companion object {
        private const val WELCOME = "welcome"
        const val OPEN_KEYBOARD_SETTINGS = "com.mandalsuraj.hushpen.OPEN_KEYBOARD_SETTINGS"
        private const val VOICE_SETTINGS = "com.mandalsuraj.hushpen.speak.VoiceSettings"
        const val OPEN_READ_ALOUD = "com.mandalsuraj.hushpen.OPEN_READ_ALOUD"
    }
}

/** Measured on an iPhone: the old page moves a third as far and gets a little darker. */
private const val STIFFNESS = 576f
private const val DIMMED = .89f
private val Move = spring(1f, STIFFNESS, IntOffset.VisibilityThreshold)
private const val PULL_MS = 500

/** A page that is pulled back stays under the finger. Let go, it goes the rest of the way and slows down at the end. */
internal class Pull(private val held: () -> Boolean) : Easing {
    private var from = 0f

    override fun transform(fraction: Float): Float {
        if (held()) from = fraction
        if (from >= 1f) return 1f
        val left = 1f - ((fraction - from) / (1f - from)).coerceIn(0f, 1f)
        return 1f - (1f - from) * left * left
    }
}

private fun route(tab: Tab, screen: Screen, id: String? = null) = listOfNotNull(tab.name, screen.name, id).joinToString("/")

/** The tab and the page of a route such as "Home/Entry/{id}". */
private fun NavBackStackEntry?.place(): Pair<Tab, Screen> {
    val parts = this?.destination?.route?.split('/') ?: return Tab.Home to Screen.Home
    return Tab.valueOf(parts[0]) to Screen.valueOf(parts[1])
}

/** Another tab comes back as it was left. A tap on the open tab goes to its first page. */
private fun NavHostController.choose(tab: Tab) {
    if (currentBackStackEntry.place().first == tab) {
        popBackStack(route(tab, tab.root), inclusive = false)
    } else {
        navigate(tab.name) {
            popUpTo(graph.findStartDestination().id) { saveState = true }
            launchSingleTop = true
            restoreState = true
        }
    }
}

/** The page whose row is marked in the list beside the open [screen]. */
private fun NavHostController.row(screen: Screen) = screen.row(previousBackStackEntry.place().second)

/** Opens a page right above the tab's own page, in place of what was open there. */
private fun NavHostController.open(tab: Tab, screen: Screen, id: String? = null) {
    val current = currentBackStackEntry
    if (current.place() == tab to screen && row(screen) == screen && current?.arguments?.getString("id") == id) return
    navigate(route(tab, screen, id)) { popUpTo(route(tab, tab.root)) }
}
