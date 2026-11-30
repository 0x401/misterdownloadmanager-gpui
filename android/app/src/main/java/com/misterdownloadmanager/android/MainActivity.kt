package com.misterdownloadmanager.android

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.util.Log
import android.view.View
import androidx.activity.OnBackPressedCallback
import androidx.core.content.IntentCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.google.androidgamesdk.GameActivity
import java.io.File

/**
 * The app's one activity: GameActivity loads libmdm.so (the manifest's `android.app.lib_name`)
 * and runs its `android_main` on a thread of its own, where MDM's interface draws (crates/android).
 */
class MainActivity : GameActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        if (detached) {
            // Opened again while the downloads went on without a screen (onDestroy): the app
            // closes as Exit does (they stop and save where they are) and starts again in a new
            // process, where they go on at once. Before GameActivity's onCreate, which would wait
            // for the destroyed activity's native side to end, which it can't (no window to close).
            Log.i("mdm", "opened again after its screen was closed: starting the app again")
            nativeEnding()
            Notices.clearRunning(applicationContext)
            Transfers.stop(applicationContext)
            startAgain(intent)
            return
        }
        if (started) {
            // A second activity in this process (onDestroy normally ends the process first): the
            // native side can't run again in it (one window event loop per process), so the app
            // starts again in a new one, this intent with it.
            Log.w("mdm", "the activity was made again in the same process: starting the app again")
            super.onCreate(savedInstanceState)
            startAgain(intent)
            return
        }
        started = true
        super.onCreate(savedInstanceState)
        // The keystore, alarms, locks and the downloads' service, for the app (libmdm.so).
        Platform.init(this)
        // A process that ended (the app relaunched, or ended by Android) left its downloads'
        // notifications behind: this one shows its own.
        Notices.clearRunning(this)
        nativeHost(Platform)
        display()
        // Started for a link (Share, or one opened with MDM): it goes to the app.
        links(intent)
        // Android 13 and later show the downloads' notification only with this permission;
        // Android 10 and older write to the Download folder only with storage's.
        val wanted = when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU -> Manifest.permission.POST_NOTIFICATIONS
            Build.VERSION.SDK_INT <= Build.VERSION_CODES.Q -> Manifest.permission.WRITE_EXTERNAL_STORAGE
            else -> null
        }
        if (wanted != null && checkSelfPermission(wanted) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(wanted), 1)
        }
        // The interface draws inside the status and navigation bars and the display's cutout, not
        // under them: the content is padded by them, and the surface MDM draws on with it. The
        // keyboard doesn't resize it (the pages laid out again during its animation and the text
        // box lost it, so it went and came back without end): the app is told how much of the
        // window it covers, and the phone's sheets and pages stand above it.
        val content = findViewById<View>(android.R.id.content)
        ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout(),
            )
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            nativeKeyboard(maxOf(0, ime.bottom - bars.bottom))
            WindowInsetsCompat.CONSUMED
        }
        // Back (the gesture, the navigation bar's button) closes the window in front, as Esc
        // does on the desktop; with nothing in front, the app goes to the background (Platform's
        // toBack, as the app decides).
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() = nativeBack()
        })
    }

    /** The soft keyboard's action key (Done, Go): Enter for the app's text box. */
    override fun onEditorAction(action: Int) {
        nativeEditorAction()
        super.onEditorAction(action)
    }

    /** A picker's answer (the "..." buttons, [Picker]). */
    @Deprecated("The picker's result, as startActivityForResult gives it")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (!Picker.result(requestCode, resultCode, data)) {
            @Suppress("DEPRECATION")
            super.onActivityResult(requestCode, resultCode, data)
        }
    }

    /** A link handed over while the app runs (singleTask: the activity on screen gets it). */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        links(intent)
    }

    /**
     * The text of a Share, or the address of a link opened with MDM, to the app's Add URL; a
     * `.torrent` file opened or shared (a content: address), copied into the cache, to its Add
     * torrent.
     */
    private fun links(intent: Intent?) {
        // The emulator's smoke test (android/README.md): a debug build downloads the address it
        // is given at once. Never in a release build.
        if (BuildConfig.DEBUG) {
            // Android relaunching the activity, as it does for a change it doesn't hand over.
            if (intent?.getBooleanExtra(TEST_RELAUNCH, false) == true) {
                intent.removeExtra(TEST_RELAUNCH)
                recreate()
                return
            }
            intent?.getStringExtra(TEST_DOWNLOAD)?.let {
                nativeTestDownload(it)
                return
            }
            intent?.getStringExtra(TEST_QUEUE)?.let {
                nativeTestQueue(it)
                return
            }
        }
        val file = when (intent?.action) {
            // A content: address only (the manifest takes no file: one, another app's path).
            Intent.ACTION_VIEW -> intent.data?.takeIf { it.scheme == "content" }
            Intent.ACTION_SEND -> IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
            else -> null
        }
        if (file != null) {
            torrent(file)
            return
        }
        val text = when (intent?.action) {
            Intent.ACTION_SEND -> intent.getStringExtra(Intent.EXTRA_TEXT)
            Intent.ACTION_VIEW -> intent.dataString
            else -> null
        }
        if (!text.isNullOrBlank()) nativeLinks(text)
    }

    /** A shared `.torrent` (16 MB at most, [Picker.copyAtMost]) copied into the cache, its path to the app. */
    private fun torrent(uri: Uri) {
        try {
            val dir = File(cacheDir, "shared").apply { mkdirs() }
            val file = File(dir, "shared-${System.currentTimeMillis()}.torrent")
            if (Picker.copyAtMost(this, uri, file, Picker.MAX_COPY)) nativeFile(file.absolutePath)
        } catch (e: Exception) {
            Log.w("mdm", "shared torrent", e)
        }
    }

    /** The screen turned, another display, the system's font size: the app draws at the new density. */
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        display()
    }

    /**
     * The display's density and the user's font scale, to the app: it draws at the display's
     * own density (`DisplayMetrics`), and scales by the font size set in the system's settings.
     */
    private fun display() {
        nativeDisplay(resources.displayMetrics.density, resources.configuration.fontScale)
    }

    /** In front: the window draws, and does the app's work again. */
    override fun onStart() {
        super.onStart()
        nativeVisible(1)
    }

    /** In the background: the app's work (queues, a download's end) goes on without a window. */
    override fun onStop() {
        nativeVisible(0)
        super.onStop()
    }

    override fun onDestroy() {
        if (!isChangingConfigurations && Transfers.wanted && keepNative()) {
            // The screen closes (the app swiped away from Recents, or Android reclaiming the
            // activity) while downloads run: they go on, the app's process with them, kept by the
            // transfer job or service and its notification (#2200). The native side stays as it
            // is, without a window, as while the app is in the background (its background runner
            // ticks it); GameActivity's onDestroy leaves it (it ends only a native side it owns).
            // Once nothing downloads, the app ends (libmdm.so's background runner); opened again
            // before, it starts again in a new process (onCreate).
            Log.i("mdm", "the screen is closed while downloads run: they go on in the background")
            nativeDetached()
            detached = true
            super.onDestroy()
            return
        }
        // The app's end, now (its downloads stop and save, the list and settings are written,
        // as Exit does): GameActivity's destruction waits for the app's thread, which can't end
        // without a window to draw, nor go on in the next activity (a process runs one window
        // event loop). So the process ends here; relaunched for a configuration change it
        // doesn't hand over (the manifest lists all it can), the app starts again in a new one,
        // its downloads going on from where they were.
        nativeEnding()
        // Nothing runs any more: the downloads' notifications and the job or service go with it.
        Notices.clearRunning(this)
        Transfers.stop(this)
        if (isChangingConfigurations) {
            Log.i("mdm", "the activity is relaunched: starting the app again")
            startAgain(null)
        } else {
            Process.killProcess(Process.myPid())
        }
        super.onDestroy()
    }

    /** The app started again in a new process with `intent` (null: as its launcher icon does). */
    private fun startAgain(intent: Intent?) = Restart.now(this, intent)

    /**
     * GameActivity's native side left running past this activity's destruction: its onDestroy
     * ends the native side only while this activity owns it (`nativeHandleOwner`), and would wait
     * for its thread, which the app's window loop can't end without a window. False if this
     * GameActivity has no such field (another version): the app ends with its screen, as before.
     */
    private fun keepNative(): Boolean = try {
        GameActivity::class.java.getDeclaredField("nativeHandleOwner")
            .apply { isAccessible = true }
            .set(null, null)
        true
    } catch (e: ReflectiveOperationException) {
        Log.w("mdm", "GameActivity's native side can't be kept: the downloads stop with the screen", e)
        false
    }

    private external fun nativeHost(platform: Any)

    private external fun nativeBack()

    private external fun nativeEnding()

    /** The activity is destroyed and the app goes on without a screen while downloads run (onDestroy). */
    private external fun nativeDetached()

    private external fun nativeEditorAction()

    private external fun nativeLinks(text: String)

    private external fun nativeFile(path: String)

    private external fun nativeTestDownload(url: String)

    private external fun nativeTestQueue(urls: String)

    private external fun nativeDisplay(density: Float, fontScale: Float)

    /** The soft keyboard's height over the window, in pixels (0: none). */
    private external fun nativeKeyboard(px: Int)

    /** 1 in front, 0 not (an Int: libmdm.so reads it the same with any JNI binding). */
    private external fun nativeVisible(visible: Int)

    private companion object {
        /** An activity has started the native side in this process (once per process). */
        @Volatile
        private var started = false

        /**
         * The activity was destroyed while downloads ran and the app goes on without a screen
         * (onDestroy): its native side still runs, and no activity can start it again in this
         * process.
         */
        @Volatile
        private var detached = false

        /** A debug build's test extra: the activity relaunched as Android does ([recreate]). */
        const val TEST_RELAUNCH = "com.misterdownloadmanager.android.TEST_RELAUNCH"

        /** A debug build's test extra: the address to download at once. */
        const val TEST_DOWNLOAD = "com.misterdownloadmanager.android.TEST_DOWNLOAD"

        /** A debug build's test extra: addresses (separated by spaces) added to the main queue, which starts. */
        const val TEST_QUEUE = "com.misterdownloadmanager.android.TEST_QUEUE"
    }
}
