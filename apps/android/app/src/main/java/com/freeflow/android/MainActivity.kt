package com.freeflow.android

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.viewModels
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Devices
import androidx.compose.material.icons.filled.DynamicFeed
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Shield
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import com.freeflow.android.ui.DevicesScreen
import com.freeflow.android.ui.FeedScreen
import com.freeflow.android.ui.FreeFlowTheme
import com.freeflow.android.ui.OnboardingScreen

class MainActivity : ComponentActivity() {
    private val viewModel: MainViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val defaultName = (application as FreeFlowApp).defaultDeviceName()
        setContent {
            FreeFlowTheme {
                FreeFlowRoot(viewModel = viewModel, defaultDeviceName = defaultName)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FreeFlowRoot(viewModel: MainViewModel, defaultDeviceName: String) {
    val ui by viewModel.uiState.collectAsState()
    val remainingClearSecs by viewModel.remainingClearSecs.collectAsState()
    val snackbarHost = remember { SnackbarHostState() }
    var tab by remember { mutableIntStateOf(0) }

    LaunchedEffect(ui.statusMessage, ui.errorMessage) {
        val msg = ui.errorMessage ?: ui.statusMessage
        if (msg != null) {
            snackbarHost.showSnackbar(msg)
            viewModel.clearBanner()
        }
    }

    val initialized = ui.nodeState?.initialized == true && ui.pendingRecoveryKey == null
    val connectedCount = ui.nodeState?.connectedPeersCount?.toInt() ?: 0
    val onlineNames = ui.nodeState?.onlinePeerNames.orEmpty()
    val presenceLabel = when {
        connectedCount == 0 -> "Standby · Local"
        connectedCount == 1 -> "Connected · ${onlineNames.firstOrNull() ?: "Peer"}"
        else -> "Connected · $connectedCount peers"
    }

    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        snackbarHost = { SnackbarHost(snackbarHost) },
        topBar = {
            if (initialized) {
                TopAppBar(
                    colors = TopAppBarDefaults.topAppBarColors(
                        containerColor = MaterialTheme.colorScheme.background
                    ),
                    title = {
                        Column {
                            Text("FreeFlow", style = MaterialTheme.typography.titleMedium)
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp)
                            ) {
                                Box(
                                    modifier = Modifier
                                        .size(7.dp)
                                        .clip(CircleShape)
                                        .background(
                                            if (connectedCount > 0) Color(0xFF34D399)
                                            else Color(0xFF52525B)
                                        )
                                )
                                Text(
                                    text = presenceLabel,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                            }
                        }
                    },
                    actions = {
                        IconButton(enabled = !ui.busy, onClick = { viewModel.syncNow() }) {
                            Icon(Icons.Default.Refresh, contentDescription = "Sync Mesh")
                        }
                    }
                )
            }
        },
        bottomBar = {
            if (initialized) {
                Column {
                    if (remainingClearSecs > 0 && ui.autoClearSecs > 0) {
                        Surface(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 12.dp, vertical = 6.dp),
                            shape = MaterialTheme.shapes.medium,
                            color = MaterialTheme.colorScheme.surface,
                            border = BorderStroke(1.dp, MaterialTheme.colorScheme.primary.copy(alpha = 0.4f))
                        ) {
                            Column {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = 12.dp, vertical = 6.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.SpaceBetween
                                ) {
                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                                    ) {
                                        Icon(
                                            Icons.Default.Shield,
                                            contentDescription = null,
                                            tint = MaterialTheme.colorScheme.secondary,
                                            modifier = Modifier.size(16.dp)
                                        )
                                        Text(
                                            text = "Clipboard clears in ${remainingClearSecs}s",
                                            style = MaterialTheme.typography.labelMedium,
                                            color = MaterialTheme.colorScheme.secondary
                                        )
                                    }
                                    TextButton(onClick = { viewModel.clearClipboardNow() }) {
                                        Icon(
                                            Icons.Default.Close,
                                            contentDescription = null,
                                            modifier = Modifier.size(14.dp)
                                        )
                                        Text(" Clear now")
                                    }
                                }
                                LinearProgressIndicator(
                                    progress = {
                                        remainingClearSecs.toFloat() / ui.autoClearSecs.toFloat()
                                    },
                                    modifier = Modifier.fillMaxWidth(),
                                    color = MaterialTheme.colorScheme.secondary,
                                    trackColor = MaterialTheme.colorScheme.surfaceVariant
                                )
                            }
                        }
                    }

                    NavigationBar(containerColor = MaterialTheme.colorScheme.surface) {
                        NavigationBarItem(
                            selected = tab == 0,
                            onClick = { tab = 0 },
                            icon = { Icon(Icons.Default.DynamicFeed, contentDescription = null) },
                            label = { Text("Feed") }
                        )
                        NavigationBarItem(
                            selected = tab == 1,
                            onClick = { tab = 1 },
                            icon = { Icon(Icons.Default.Devices, contentDescription = null) },
                            label = { Text("Devices") }
                        )
                    }
                }
            }
        }
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
        ) {
            when {
                ui.loading -> {
                    CircularProgressIndicator(modifier = Modifier.align(Alignment.Center))
                }
                !initialized -> {
                    OnboardingScreen(
                        defaultDeviceName = defaultDeviceName,
                        busy = ui.busy,
                        pendingRecoveryKey = ui.pendingRecoveryKey,
                        onInitVault = viewModel::initVault,
                        onPairWithOffer = viewModel::pairWithOffer,
                        onConfirmRecoveryKey = viewModel::confirmRecoveryKeySaved
                    )
                }
                tab == 0 -> {
                    FeedScreen(
                        items = ui.nodeState?.items.orEmpty(),
                        busy = ui.busy,
                        autoClearSecs = ui.autoClearSecs,
                        onPostText = viewModel::postText,
                        onCopyItem = viewModel::copyItem,
                        onDownloadItem = viewModel::downloadItem,
                        onEvictCache = viewModel::evictLocalCache,
                        onDeleteItem = viewModel::deleteItem
                    )
                }
                else -> {
                    DevicesScreen(
                        peers = ui.nodeState?.peers.orEmpty(),
                        currentEpoch = ui.nodeState?.currentEpoch ?: 0uL,
                        storage = ui.nodeState?.storage,
                        busy = ui.busy,
                        onRevokeDevice = viewModel::revokeDevice
                    )
                }
            }
        }
    }
}
