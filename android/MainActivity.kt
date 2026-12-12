package dev.dioxus.main

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.provider.DocumentsContract
import android.provider.Settings
import android.webkit.MimeTypeMap
import androidx.activity.OnBackPressedCallback
import java.io.File
import java.lang.ref.WeakReference
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

typealias BuildConfig = com.inferno214221.musicplayer.BuildConfig

// dx takes only this one Kotlin file, so all of the app's Kotlin is here.

class MainActivity : WryActivity() {
    /** Whether permission to post notifications has been asked for since the app started. */
    private var askedToNotify = false

    override fun onCreate(savedInstanceState: Bundle?) {
        // Before Rust starts, which it does as the activity is created.
        RustBridge.attach(this)
        super.onCreate(savedInstanceState)
        // "All files access" has no prompt, only a page in the settings, which is opened at launch
        // until it's given.
        if (!Environment.isExternalStorageManager()) {
            val intent = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION)
            intent.data = Uri.parse("package:$packageName")
            startActivity(intent)
        }
        // Back, as a button or a gesture, goes to Rust, which decides what it does, rather than
        // closing the app.
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() = RustBridge.onBack()
        })
    }

    override fun onResume() {
        super.onResume()
        // Only once all files access is given, so that it isn't asked over the settings' page, and
        // only once while the app runs, as closing the prompt resumes the activity.
        val granted = checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        if (Environment.isExternalStorageManager() && !granted && !askedToNotify) {
            askedToNotify = true
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
    }

    @Deprecated("Still the simplest way to get a picker's result")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        val uri = if (resultCode == Activity.RESULT_OK) data?.data else null
        RustBridge.onPicked(this, requestCode, uri)
    }
}

/** Calls between Kotlin and Rust, whose side is in `src/platform/android/bridge.rs`. */
object RustBridge {
    /** What Rust asks a picker for, as the request code of its activity. */
    private const val PICK_DIRECTORY = 0
    private const val PICK_IMAGE = 1
    /** Where an image picked is copied, as it may not be a file. */
    private const val PICKED_IMAGE = "picked-image"
    /** Android's own storage, whose documents are files with paths. */
    private const val EXTERNAL_STORAGE = "com.android.externalstorage.documents"

    /** The longest side of the cover that the MediaSession is given, which it needs no more of. */
    private const val COVER_SIZE = 512

    private lateinit var activity: WeakReference<Activity>
    /** For the service, which outlives the activity. */
    private lateinit var context: Context
    private val main = Handler(Looper.getMainLooper())

    /** What the media notification shows, if anything is playing. Only used on the main thread. */
    var nowPlaying: NowPlaying? = null
        private set
    var cover: Bitmap? = null
        private set

    fun attach(activity: Activity) {
        this.activity = WeakReference(activity)
        context = activity.applicationContext
        register(activity.filesDir.absolutePath)
    }

    /** Gives Rust what it needs of Android before it starts. */
    @JvmStatic private external fun register(dataDir: String)

    /** What a picker picked, or null if it picked nothing, or nothing with a path. */
    @JvmStatic private external fun picked(path: String?)

    /**
     * Something that the MediaSession was asked to do: "play", "pause", "next", "previous", "stop",
     * or "seek", to `position`, in milliseconds.
     */
    @JvmStatic external fun onMediaAction(action: String, position: Long)

    /** Back was pressed, or the Back gesture made. */
    @JvmStatic external fun onBack()

    /** Called from Rust when what's playing changes, or whether it's playing, or its position jumps. */
    @JvmStatic fun update(title: String, artist: String, album: String, duration: Long, position: Long, playing: Boolean) {
        main.post {
            nowPlaying = NowPlaying(title, artist, album, duration, position, playing)
            val service = PlaybackService.instance
            if (service != null) {
                service.render()
            } else {
                context.startForegroundService(Intent(context, PlaybackService::class.java))
            }
        }
    }

    /** Called from Rust with the bytes of the current cover's file, or null without one. */
    @JvmStatic fun setCover(image: ByteArray?) {
        // Decoded here, on Rust's thread, rather than the main one.
        val bitmap = image?.let { decodeCover(it) }
        main.post {
            cover = bitmap
            PlaybackService.instance?.render()
        }
    }

    /** The next notice's notification, so that each is shown rather than replacing the last. */
    private val nextNotice = AtomicInteger(PlaybackService.NOTIFICATION + 1)

    /**
     * Called from Rust to post a notice, at `level`: 0 for information, 1 for warnings and 2 for
     * errors. Returns whether notifications are allowed.
     */
    @JvmStatic fun notify(level: Int, summary: String, body: String?): Boolean {
        val manager = context.getSystemService(NotificationManager::class.java)
        if (!manager.areNotificationsEnabled()) return false
        val (channel, name, importance, icon) = when (level) {
            0 -> Quad("info", "Information", NotificationManager.IMPORTANCE_LOW, android.R.drawable.ic_dialog_info)
            1 -> Quad("warnings", "Warnings", NotificationManager.IMPORTANCE_DEFAULT, android.R.drawable.ic_dialog_alert)
            else -> Quad("errors", "Errors", NotificationManager.IMPORTANCE_HIGH, android.R.drawable.ic_dialog_alert)
        }
        manager.createNotificationChannel(NotificationChannel(channel, name, importance))
        val notification = Notification.Builder(context, channel)
            .setSmallIcon(icon)
            .setContentTitle(summary)
            .setAutoCancel(true)
        if (body != null) {
            notification.setContentText(body).setStyle(Notification.BigTextStyle().bigText(body))
        }
        manager.notify(nextNotice.getAndIncrement(), notification.build())
        return true
    }

    private data class Quad(val channel: String, val name: String, val importance: Int, val icon: Int)

    /** Called from Rust once nothing is playing. */
    @JvmStatic fun stop() {
        main.post {
            nowPlaying = null
            context.stopService(Intent(context, PlaybackService::class.java))
        }
    }

    /** Decodes an image no larger than it needs to be, or null if it can't be. */
    private fun decodeCover(image: ByteArray): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(image, 0, image.size, bounds)
        var sample = 1
        while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= COVER_SIZE) sample *= 2
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        return BitmapFactory.decodeByteArray(image, 0, image.size, options)
    }

    /** Called from Rust to open a picker, with what it's for. */
    @JvmStatic fun pick(kind: Int) {
        main.post {
            val intent = when (kind) {
                PICK_DIRECTORY -> Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                else -> Intent(Intent.ACTION_GET_CONTENT)
                    .setType("image/*")
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .putExtra(
                        Intent.EXTRA_MIME_TYPES,
                        arrayOf("image/jpeg", "image/png", "image/webp", "image/svg+xml"),
                    )
            }
            val activity = activity.get()
            if (activity == null) {
                picked(null)
            } else {
                @Suppress("DEPRECATION")
                activity.startActivityForResult(intent, kind)
            }
        }
    }

    fun onPicked(activity: Activity, requestCode: Int, uri: Uri?) {
        // Others, such as dx's own, aren't Rust's.
        if (requestCode != PICK_DIRECTORY && requestCode != PICK_IMAGE) return
        when {
            uri == null -> picked(null)
            requestCode == PICK_DIRECTORY -> picked(directoryPath(uri))
            // Copying could take a moment, which the interface shouldn't wait for.
            else -> thread { picked(copyImage(activity, uri)) }
        }
    }

    /**
     * The path of a directory on the device's own storage or an SD card, whose IDs are the volume
     * and the path within it, such as `primary:Music/albums`.
     */
    private fun directoryPath(uri: Uri): String? {
        if (uri.authority != EXTERNAL_STORAGE) return null
        val parts = DocumentsContract.getTreeDocumentId(uri).split(":", limit = 2)
        if (parts.size != 2) return null
        val (volume, path) = parts
        val root = if (volume == "primary") Environment.getExternalStorageDirectory().path else "/storage/$volume"
        return if (path.isEmpty()) root else "$root/$path"
    }

    /** Copies an image into the cache, with the extension of its type, returning its path. */
    private fun copyImage(activity: Activity, uri: Uri): String? = try {
        val type = activity.contentResolver.getType(uri)
        val extension = MimeTypeMap.getSingleton().getExtensionFromMimeType(type) ?: "jpg"
        // Only the latest is kept, whatever its extension.
        activity.cacheDir.listFiles { file -> file.name.startsWith(PICKED_IMAGE) }?.forEach { it.delete() }
        val copy = File(activity.cacheDir, "$PICKED_IMAGE.$extension")
        activity.contentResolver.openInputStream(uri)!!.use { input ->
            copy.outputStream().use { output -> input.copyTo(output) }
        }
        copy.absolutePath
    } catch (error: Exception) {
        null
    }
}

/** What the media notification shows. Times are in milliseconds. */
data class NowPlaying(
    val title: String,
    val artist: String,
    val album: String,
    val duration: Long,
    val position: Long,
    val playing: Boolean,
)

/**
 * Keeps the app running while it plays, with a media notification, and a MediaSession through
 * which the notification, the lock screen and Bluetooth devices control playback. It shows what
 * `RustBridge` was last told, and runs until Rust stops it.
 */
class PlaybackService : Service() {
    companion object {
        var instance: PlaybackService? = null
            private set
        private const val CHANNEL = "playback"
        const val NOTIFICATION = 1
        private const val ACTIONS = PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
            PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_SKIP_TO_NEXT or
            PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_STOP or
            PlaybackState.ACTION_SEEK_TO
    }

    private lateinit var session: MediaSession
    private lateinit var wakeLock: PowerManager.WakeLock

    override fun onCreate() {
        super.onCreate()
        instance = this
        val channel = NotificationChannel(CHANNEL, "Playback", NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        session = MediaSession(this, "MusicPlayer")
        session.setCallback(object : MediaSession.Callback() {
            override fun onPlay() = RustBridge.onMediaAction("play", 0)
            override fun onPause() = RustBridge.onMediaAction("pause", 0)
            override fun onSkipToNext() = RustBridge.onMediaAction("next", 0)
            override fun onSkipToPrevious() = RustBridge.onMediaAction("previous", 0)
            override fun onStop() = RustBridge.onMediaAction("stop", 0)
            override fun onSeekTo(position: Long) = RustBridge.onMediaAction("seek", position)
        })
        session.isActive = true
        // So that decoding goes on with the screen off. Only held while playing.
        wakeLock = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "MusicPlayer:playback")
        wakeLock.setReferenceCounted(false)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (RustBridge.nowPlaying != null) {
            render()
        } else {
            // Stopped before it started, but it must still be shown in the foreground once.
            startForeground(NOTIFICATION, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
            stopSelf()
        }
        return START_NOT_STICKY
    }

    /** Shows what `RustBridge` was last told. */
    fun render() {
        val playing = RustBridge.nowPlaying ?: return
        val metadata = MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE, playing.title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, playing.artist)
            .putString(MediaMetadata.METADATA_KEY_ALBUM, playing.album)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, playing.duration)
        RustBridge.cover?.let { metadata.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) }
        session.setMetadata(metadata.build())
        // The session moves the position on itself while playing, from when it was given.
        val state = if (playing.playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED
        val speed = if (playing.playing) 1f else 0f
        session.setPlaybackState(
            PlaybackState.Builder()
                .setActions(ACTIONS)
                .setState(state, playing.position, speed, SystemClock.elapsedRealtime())
                .build()
        )
        if (playing.playing) wakeLock.acquire() else wakeLock.release()
        startForeground(NOTIFICATION, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
    }

    /** The media notification, which opens the app when selected. */
    private fun notification(): Notification {
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val playing = RustBridge.nowPlaying
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setContentTitle(playing?.title ?: "Music Player")
            .setContentText(playing?.artist ?: "")
            .setLargeIcon(RustBridge.cover)
            .setContentIntent(open)
            .setStyle(Notification.MediaStyle().setMediaSession(session.sessionToken))
            .build()
    }

    override fun onDestroy() {
        session.release()
        wakeLock.release()
        instance = null
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null
}
