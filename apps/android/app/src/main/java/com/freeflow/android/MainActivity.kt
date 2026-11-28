package com.freeflow.android

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.viewModels
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Devices
import androidx.compose.material.icons.filled.DynamicFeed
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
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

    Scaffold(
        snackbarHost = { SnackbarHost(snackbarHost) },
        topBar = {
            if (initialized) {
                TopAppBar(
                    title = { Text("FreeFlow") },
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
                NavigationBar {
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
