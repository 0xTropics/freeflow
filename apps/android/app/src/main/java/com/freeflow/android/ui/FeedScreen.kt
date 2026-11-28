package com.freeflow.android.ui

import android.graphics.BitmapFactory
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.DeleteOutline
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.LocalFireDepartment
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Send
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import uniffi.freeflow_ffi.FfiFeedItem

@Composable
fun FeedScreen(
    items: List<FfiFeedItem>,
    busy: Boolean,
    autoClearSecs: Int,
    onPostText: (String, Boolean) -> Unit,
    onCopyItem: (String, String) -> Unit,
    onDownloadItem: (String, String) -> Unit,
    onEvictCache: (String) -> Unit,
    onDeleteItem: (String) -> Unit
) {
    var draft by remember { mutableStateOf("") }
    var burnMode by remember { mutableStateOf(false) }
    val revealed = remember { mutableStateMapOf<String, Boolean>() }

    Column(modifier = Modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            OutlinedTextField(
                value = draft,
                onValueChange = { draft = it },
                placeholder = { Text("Paste a secret, API key, or note...") },
                minLines = 2,
                maxLines = 4,
                modifier = Modifier.fillMaxWidth()
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                FilterChip(
                    selected = burnMode,
                    onClick = { burnMode = !burnMode },
                    leadingIcon = {
                        Icon(Icons.Default.LocalFireDepartment, contentDescription = null)
                    },
                    label = { Text(if (burnMode) "Burn: 1h · 3x" else "Keep forever") }
                )
                Button(
                    enabled = !busy && draft.isNotBlank(),
                    onClick = {
                        onPostText(draft, burnMode)
                        draft = ""
                    }
                ) {
                    Icon(Icons.Default.Send, contentDescription = null)
                    Text(" Send", modifier = Modifier.padding(start = 4.dp))
                }
            }
        }

        if (items.isEmpty()) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(32.dp),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally
            ) {
                Icon(
                    Icons.Default.Lock,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant
                )
                Text(
                    text = "Feed is empty",
                    style = MaterialTheme.typography.titleSmall,
                    modifier = Modifier.padding(top = 8.dp)
                )
                Text(
                    text = "Use any app's Share button and pick FreeFlow to send photos, videos, or links.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
        } else {
            LazyColumn(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(horizontal = 14.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                items(items, key = { it.itemId }) { item ->
                    val isText = item.kind == "Text"
                    val isBurn = item.maxCopies != null || item.expiresAtUnix != null
                    val isRevealed = revealed[item.itemId] == true
                    val thumbBitmap = remember(item.itemId, item.thumbnailBytes) {
                        item.thumbnailBytes?.let { bytes ->
                            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
                        }
                    }

                    Card(
                        modifier = Modifier.fillMaxWidth(),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
                        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline)
                    ) {
                        Column(
                            modifier = Modifier.padding(12.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Text(
                                    text = if (isText) "Secret Snippet" else item.titleOrFilename,
                                    style = MaterialTheme.typography.titleSmall
                                )
                                if (isBurn) {
                                    AssistChip(
                                        onClick = {},
                                        label = {
                                            val label = item.maxCopies?.let {
                                                "${item.copyCount}/$it"
                                            } ?: "TTL"
                                            Text(label)
                                        }
                                    )
                                }
                            }

                            if (isText && item.textBody != null) {
                                val textModifier = Modifier
                                    .fillMaxWidth()
                                    .clickable { revealed[item.itemId] = !isRevealed }
                                    .let { m ->
                                        if (isBurn && !isRevealed) m.blur(6.dp) else m
                                    }
                                Text(
                                    text = item.textBody!!,
                                    fontFamily = FontFamily.Monospace,
                                    style = MaterialTheme.typography.bodySmall,
                                    modifier = textModifier
                                )
                            } else {
                                thumbBitmap?.let { bmp ->
                                    Box(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .heightIn(max = 180.dp)
                                            .clip(RoundedCornerShape(10.dp))
                                    ) {
                                        Image(
                                            bitmap = bmp,
                                            contentDescription = item.titleOrFilename,
                                            contentScale = ContentScale.Crop,
                                            modifier = Modifier.fillMaxWidth()
                                        )
                                        Surface(
                                            color = Color.Black.copy(alpha = 0.7f),
                                            shape = RoundedCornerShape(6.dp),
                                            modifier = Modifier
                                                .align(Alignment.BottomEnd)
                                                .padding(8.dp)
                                        ) {
                                            Text(
                                                text = "E2EE Preview",
                                                style = MaterialTheme.typography.labelSmall,
                                                modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp)
                                            )
                                        }
                                    }
                                }
                                Text(
                                    text = "${formatBytes(item.byteSize)} · ${item.availability}",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                            }

                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                if (isText && item.textBody != null) {
                                    OutlinedButton(
                                        enabled = !busy,
                                        onClick = { onCopyItem(item.itemId, item.textBody!!) }
                                    ) {
                                        Icon(Icons.Default.ContentCopy, contentDescription = null)
                                        Text(
                                            text = if (autoClearSecs > 0) " Copy (${autoClearSecs}s)" else " Copy"
                                        )
                                    }
                                } else {
                                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                        OutlinedButton(
                                            enabled = !busy,
                                            onClick = {
                                                onDownloadItem(item.itemId, item.titleOrFilename)
                                            }
                                        ) {
                                            Icon(Icons.Default.Download, contentDescription = null)
                                            Text(" Save")
                                        }
                                        if (item.availability == "Complete") {
                                            OutlinedButton(
                                                enabled = !busy,
                                                onClick = { onEvictCache(item.itemId) }
                                            ) {
                                                Text("Evict")
                                            }
                                        }
                                    }
                                }

                                IconButton(
                                    enabled = !busy,
                                    onClick = { onDeleteItem(item.itemId) }
                                ) {
                                    Icon(
                                        Icons.Default.DeleteOutline,
                                        contentDescription = "Delete everywhere"
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

private fun formatBytes(bytes: ULong): String {
    val b = bytes.toLong()
    if (b < 1024L) return "$b B"
    if (b < 1024L * 1024L) return "${b / 1024L} KiB"
    return String.format("%.2f MiB", b / (1024.0 * 1024.0))
}
