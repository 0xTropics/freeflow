package com.freeflow.android

import android.app.Application
import android.os.Environment
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.freeflow_ffi.FfiNodeState
import java.io.File

data class MainUiState(
    val loading: Boolean = true,
    val busy: Boolean = false,
    val nodeState: FfiNodeState? = null,
    val pendingRecoveryKey: String? = null,
    val statusMessage: String? = null,
    val errorMessage: String? = null,
    val autoClearSecs: Int = 45
)

class MainViewModel(application: Application) : AndroidViewModel(application) {
    private val app = application as FreeFlowApp
    private val client = app.client

    private val _uiState = MutableStateFlow(MainUiState())
    val uiState: StateFlow<MainUiState> = _uiState.asStateFlow()
    val remainingClearSecs: StateFlow<Int> = app.clipboardHelper.remainingClearSecs

    init {
        loadOrOpen()
    }

    private fun loadOrOpen() {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    client.openIfExists("0.0.0.0:4433", null)
                }
            }.onSuccess { state ->
                _uiState.update { it.copy(loading = false, nodeState = state) }
            }.onFailure { err ->
                _uiState.update { it.copy(loading = false, errorMessage = err.message) }
            }
        }
    }

    fun initVault(deviceName: String) {
        runAction {
            val res = client.initVault(
                deviceName.ifBlank { app.defaultDeviceName() },
                "0.0.0.0:4433",
                null
            )
            _uiState.update {
                it.copy(nodeState = res.state, pendingRecoveryKey = res.recoveryKey)
            }
        }
    }

    fun confirmRecoveryKeySaved() {
        _uiState.update { it.copy(pendingRecoveryKey = null) }
    }

    fun pairWithOffer(deviceName: String, offerJson: String) {
        runAction {
            val res = client.pairWithOffer(
                deviceName.ifBlank { app.defaultDeviceName() },
                offerJson,
                "0.0.0.0:4433",
                null
            )
            _uiState.update {
                it.copy(
                    nodeState = res.state,
                    statusMessage = "Paired! SAS code: ${res.sasCode}"
                )
            }
        }
    }

    fun syncNow() {
        runAction {
            val next = client.syncNow()
            _uiState.update { it.copy(nodeState = next, statusMessage = "Mesh synced") }
        }
    }

    fun postText(text: String, burnMode: Boolean) {
        if (text.isBlank()) return
        runAction {
            client.postText(text, burnMode)
            val next = client.getState()
            _uiState.update { it.copy(nodeState = next, statusMessage = "Encrypted & sent") }
        }
    }

    fun copyItem(itemId: String, textBody: String) {
        val autoClear = _uiState.value.autoClearSecs
        app.clipboardHelper.copySecret(textBody, autoClear)
        runAction {
            val outcome = client.recordCopy(itemId)
            val next = client.getState()
            val note = buildString {
                append("Copied")
                if (autoClear > 0) append(" · clears in ${autoClear}s")
                if (outcome.burnedNow) {
                    append(" · BURNED")
                } else if (outcome.maxCopies != null) {
                    append(" · ${outcome.count}/${outcome.maxCopies}")
                }
            }
            _uiState.update { it.copy(nodeState = next, statusMessage = note) }
        }
    }

    fun downloadItem(itemId: String, filename: String) {
        runAction {
            val dir = app.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: app.filesDir
            val dest = File(dir, filename)
            client.downloadItemBlob(itemId, dest.absolutePath)
            val next = client.getState()
            _uiState.update {
                it.copy(nodeState = next, statusMessage = "Saved to ${dest.name}")
            }
        }
    }

    fun evictLocalCache(itemId: String) {
        runAction {
            client.evictLocalCache(itemId)
            val next = client.getState()
            _uiState.update {
                it.copy(
                    nodeState = next,
                    statusMessage = "Freed local storage (kept on Blind Replica)"
                )
            }
        }
    }

    fun deleteItem(itemId: String) {
        runAction {
            client.deleteItem(itemId)
            val next = client.getState()
            _uiState.update { it.copy(nodeState = next, statusMessage = "Deleted everywhere") }
        }
    }

    fun revokeDevice(deviceIdHex: String, displayName: String) {
        runAction {
            client.revokeDevice(deviceIdHex)
            val next = client.getState()
            _uiState.update {
                it.copy(nodeState = next, statusMessage = "Revoked $displayName & rotated epoch")
            }
        }
    }

    fun clearBanner() {
        _uiState.update { it.copy(statusMessage = null, errorMessage = null) }
    }

    fun clearClipboardNow() {
        app.clipboardHelper.clearNow()
        _uiState.update { it.copy(statusMessage = "Clipboard wiped immediately") }
    }

    private fun runAction(block: suspend () -> Unit) {
        viewModelScope.launch {
            _uiState.update { it.copy(busy = true, errorMessage = null) }
            runCatching {
                withContext(Dispatchers.IO) { block() }
            }.onFailure { err ->
                _uiState.update { it.copy(errorMessage = err.message ?: err.toString()) }
            }
            _uiState.update { it.copy(busy = false) }
        }
    }
}
