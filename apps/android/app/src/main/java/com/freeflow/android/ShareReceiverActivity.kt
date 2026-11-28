package com.freeflow.android

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.freeflow.android.ui.FreeFlowTheme
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.UUID

class ShareReceiverActivity : ComponentActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val sharedText = intent?.getStringExtra(Intent.EXTRA_TEXT)
        val sharedUris = extractUris(intent)

        setContent {
            FreeFlowTheme {
                val scope = rememberCoroutineScope()
                var burnMode by remember { mutableStateOf(false) }
                var sending by remember { mutableStateOf(false) }
                var error by remember { mutableStateOf<String?>(null) }

                Surface(
                    shape = MaterialTheme.shapes.large,
                    tonalElevation = 6.dp
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(20.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp)
                    ) {
                        Text(
                            text = "Share to FreeFlow",
                            style = MaterialTheme.typography.titleMedium
                        )
                        val summary = when {
                            sharedUris.isNotEmpty() -> "${sharedUris.size} file(s) / media item(s)"
                            !sharedText.isNullOrBlank() -> sharedText.take(160)
                            else -> "Nothing to share"
                        }
                        Text(
                            text = summary,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )

                        FilterChip(
                            selected = burnMode,
                            onClick = { burnMode = !burnMode },
                            label = {
                                Text(if (burnMode) "Burn: 1h TTL · 3 copies" else "Keep forever")
                            }
                        )

                        error?.let {
                            Text(
                                text = it,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.error
                            )
                        }

                        Spacer(Modifier.height(4.dp))
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            OutlinedButton(
                                onClick = { finish() },
                                modifier = Modifier.weight(1f),
                                enabled = !sending
                            ) {
                                Text("Cancel")
                            }
                            Button(
                                modifier = Modifier.weight(1f),
                                enabled = !sending && (sharedUris.isNotEmpty() || !sharedText.isNullOrBlank()),
                                onClick = {
                                    sending = true
                                    error = null
                                    scope.launch {
                                        runCatching {
                                            withContext(Dispatchers.IO) {
                                                uploadSharedPayload(sharedText, sharedUris, burnMode)
                                            }
                                        }.onSuccess {
                                            finish()
                                        }.onFailure { err ->
                                            error = err.message ?: err.toString()
                                            sending = false
                                        }
                                    }
                                }
                            ) {
                                Text(if (sending) "Encrypting..." else "Send E2EE")
                            }
                        }
                    }
                }
            }
        }
    }

    private fun uploadSharedPayload(text: String?, uris: List<Uri>, burnMode: Boolean) {
        val app = application as FreeFlowApp
        val client = app.client
        if (!client.isInitialized()) {
            error("Open FreeFlow and pair with your vault first.")
        }
        client.openIfExists("0.0.0.0:4433", null)

        if (uris.isEmpty() && !text.isNullOrBlank()) {
            client.postText(text, burnMode)
            return
        }

        for (uri in uris) {
            val displayName = resolveDisplayName(uri) ?: "shared_${UUID.randomUUID()}"
            val tempFile = File(cacheDir, "${UUID.randomUUID()}_$displayName")
            try {
                contentResolver.openInputStream(uri)?.use { input ->
                    tempFile.outputStream().use { output -> input.copyTo(output) }
                } ?: error("Unable to read shared URI")
                client.postFile(tempFile.absolutePath, displayName, burnMode)
            } finally {
                tempFile.delete()
            }
        }
    }

    private fun resolveDisplayName(uri: Uri): String? {
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (idx >= 0) return cursor.getString(idx)
                }
            }
        return uri.lastPathSegment
    }

    private fun extractUris(intent: Intent?): List<Uri> {
        if (intent == null) return emptyList()
        return when (intent.action) {
            Intent.ACTION_SEND -> listOfNotNull(
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableExtra(Intent.EXTRA_STREAM)
                }
            )
            Intent.ACTION_SEND_MULTIPLE -> {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                        ?: emptyList()
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM) ?: emptyList()
                }
            }
            else -> emptyList()
        }
    }
}
