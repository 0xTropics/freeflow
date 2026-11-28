package com.freeflow.android

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.PersistableBundle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import java.util.concurrent.atomic.AtomicLong

class ClipboardHelper(context: Context) {
    private val manager = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
    private val generation = AtomicLong(0)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var countdownJob: Job? = null

    private val _remainingClearSecs = MutableStateFlow(0)
    val remainingClearSecs: StateFlow<Int> = _remainingClearSecs.asStateFlow()

    fun copySecret(text: String, autoClearSeconds: Int = 45) {
        val clip = ClipData.newPlainText("FreeFlow", text)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            clip.description.extras = PersistableBundle().apply {
                putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
            }
        } else {
            clip.description.extras = PersistableBundle().apply {
                putBoolean("android.content.extra.IS_SENSITIVE", true)
            }
        }
        manager.setPrimaryClip(clip)

        val myGen = generation.incrementAndGet()
        countdownJob?.cancel()

        if (autoClearSeconds > 0) {
            _remainingClearSecs.value = autoClearSeconds
            countdownJob = scope.launch {
                for (rem in autoClearSeconds downTo 1) {
                    if (generation.get() != myGen) return@launch
                    _remainingClearSecs.value = rem
                    delay(1000L)
                }
                if (generation.get() == myGen) {
                    wipeOsClipboard()
                    _remainingClearSecs.value = 0
                }
            }
        } else {
            _remainingClearSecs.value = 0
        }
    }

    fun clearNow() {
        generation.incrementAndGet()
        countdownJob?.cancel()
        _remainingClearSecs.value = 0
        wipeOsClipboard()
    }

    private fun wipeOsClipboard() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            manager.clearPrimaryClip()
        } else {
            manager.setPrimaryClip(ClipData.newPlainText("", ""))
        }
    }
}
