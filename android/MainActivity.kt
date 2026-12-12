package dev.dioxus.main

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.provider.Settings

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
}

/** Calls between Kotlin and Rust, whose side is in `src/platform/android/bridge.rs`. */
object RustBridge {
    fun attach(context: Context) {
        register(context.filesDir.absolutePath)
    }

    /** Gives Rust what it needs of Android before it starts. */
    @JvmStatic private external fun register(dataDir: String)
}
