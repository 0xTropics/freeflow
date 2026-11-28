package com.freeflow.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import uniffi.freeflow_ffi.FfiPeer
import uniffi.freeflow_ffi.FfiStorageStats

@Composable
fun DevicesScreen(
    peers: List<FfiPeer>,
    currentEpoch: ULong,
    storage: FfiStorageStats?,
    busy: Boolean,
    onRevokeDevice: (String, String) -> Unit
) {
    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        item {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("Mesh Devices", style = MaterialTheme.typography.titleMedium)
                Text(
                    text = "Epoch $currentEpoch",
                    fontFamily = FontFamily.Monospace,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.primary
                )
            }
        }

        items(peers, key = { it.deviceId }) { peer ->
            val revoked = peer.revokedAtUnix != null
            Card(modifier = Modifier.fillMaxWidth()) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(12.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(2.dp)
                    ) {
                        Text(
                            text = if (peer.isSelf) "${peer.displayName} (This phone)" else peer.displayName,
                            style = MaterialTheme.typography.titleSmall
                        )
                        Text(
                            text = "${peer.role} · ${peer.shortId}",
                            fontFamily = FontFamily.Monospace,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                    if (!peer.isSelf && !revoked) {
                        OutlinedButton(
                            enabled = !busy,
                            colors = ButtonDefaults.outlinedButtonColors(
                                contentColor = MaterialTheme.colorScheme.error
                            ),
                            onClick = { onRevokeDevice(peer.deviceId, peer.displayName) }
                        ) {
                            Text("Revoke")
                        }
                    } else if (revoked) {
                        Text(
                            text = "Revoked",
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.error
                        )
                    }
                }
            }
        }

        storage?.let { s ->
            item {
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(
                        modifier = Modifier.padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        Text("Local Storage", style = MaterialTheme.typography.titleSmall)
                        Text(
                            "Active items: ${s.activeItems} / ${s.totalItems}",
                            style = MaterialTheme.typography.bodySmall
                        )
                        Text(
                            "Cached chunks: ${s.localChunksCount} (${s.localBlobBytes} B)",
                            style = MaterialTheme.typography.bodySmall
                        )
                        Text(
                            "Signed events: ${s.eventCount}",
                            style = MaterialTheme.typography.bodySmall
                        )
                    }
                }
            }
        }
    }
}
