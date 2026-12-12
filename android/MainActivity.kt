package dev.dioxus.main

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import android.provider.Settings
import android.webkit.MimeTypeMap
import java.io.File
import java.lang.ref.WeakReference
import kotlin.concurrent.thread

typealias BuildConfig = com.inferno214221.musicplayer.BuildConfig

// dx takes only this one Kotlin file, so all of the app's Kotlin is here.

class MainActivity : WryActivity() {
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

    private lateinit var activity: WeakReference<Activity>
    private val main = Handler(Looper.getMainLooper())

    fun attach(activity: Activity) {
        this.activity = WeakReference(activity)
        register(activity.filesDir.absolutePath)
    }

    /** Gives Rust what it needs of Android before it starts. */
    @JvmStatic private external fun register(dataDir: String)

    /** What a picker picked, or null if it picked nothing, or nothing with a path. */
    @JvmStatic private external fun picked(path: String?)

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
