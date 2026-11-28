package com.freeflow.android

import android.app.Application
import android.os.Build
import uniffi.freeflow_ffi.FreeFlowMobileClient
import java.io.File

class FreeFlowApp : Application() {
    lateinit var client: FreeFlowMobileClient
        private set
    lateinit var clipboardHelper: ClipboardHelper
        private set

    override fun onCreate() {
        super.onCreate()
        val vaultDir = File(filesDir, "freeflow_vault").apply { mkdirs() }
        // Tiered sync: metadata + items up to 5 MiB sync eagerly; larger media downloads on-demand.
        client = FreeFlowMobileClient(
            dataDir = vaultDir.absolutePath,
            eagerThresholdBytes = 5_242_880uL
        )
        clipboardHelper = ClipboardHelper(this)
    }

    fun defaultDeviceName(): String =
        "${Build.MANUFACTURER.replaceFirstChar { it.uppercase() }} ${Build.MODEL}"

    override fun onTerminate() {
        client.shutdown()
        super.onTerminate()
    }
}
