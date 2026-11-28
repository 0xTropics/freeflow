package com.freeflow.android.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material.icons.filled.Shield
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions

@Composable
fun OnboardingScreen(
    defaultDeviceName: String,
    busy: Boolean,
    pendingRecoveryKey: String?,
    onInitVault: (String) -> Unit,
    onPairWithOffer: (String, String) -> Unit,
    onConfirmRecoveryKey: () -> Unit
) {
    var joinMode by remember { mutableStateOf(true) }
    var deviceName by remember { mutableStateOf(defaultDeviceName) }
    var offerJson by remember { mutableStateOf("") }
    var ackRecovery by remember { mutableStateOf(false) }

    val qrScanner = rememberLauncherForActivityResult(ScanContract()) { result ->
        result.contents?.let { scanned ->
            offerJson = scanned
        }
    }

    if (pendingRecoveryKey != null) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(20.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            Text(
                text = "Save Your One-Time Recovery Key",
                style = MaterialTheme.typography.titleLarge,
                color = MaterialTheme.colorScheme.primary
            )
            Text(
                text = "Store this checksummed recovery key offline. It cannot be displayed again.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
            Card(modifier = Modifier.fillMaxWidth()) {
                Text(
                    text = pendingRecoveryKey,
                    fontFamily = FontFamily.Monospace,
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(16.dp)
                )
            }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.fillMaxWidth()
            ) {
                Checkbox(
                    checked = ackRecovery,
                    onCheckedChange = { ackRecovery = it }
                )
                Text(
                    text = "I have safely stored this recovery key offline.",
                    style = MaterialTheme.typography.bodySmall
                )
            }
            Button(
                enabled = ackRecovery,
                onClick = onConfirmRecoveryKey,
                modifier = Modifier.fillMaxWidth()
            ) {
                Text("Open Encrypted Feed")
            }
        }
        return
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(20.dp)
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(14.dp)
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            Icon(
                imageVector = Icons.Default.Shield,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.primary
            )
            Column {
                Text("FreeFlow", style = MaterialTheme.typography.titleLarge)
                Text(
                    "Zero-cloud E2EE mesh over Tailscale",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
        }

        SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
            SegmentedButton(
                selected = joinMode,
                onClick = { joinMode = true },
                shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2)
            ) {
                Text("Join Vault")
            }
            SegmentedButton(
                selected = !joinMode,
                onClick = { joinMode = false },
                shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2)
            ) {
                Text("New Vault")
            }
        }

        OutlinedTextField(
            value = deviceName,
            onValueChange = { deviceName = it },
            label = { Text("Device Name") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth()
        )

        if (joinMode) {
            OutlinedButton(
                onClick = {
                    val opts = ScanOptions().apply {
                        setPrompt("Scan FreeFlow Pairing QR")
                        setBeepEnabled(false)
                        setOrientationLocked(true)
                    }
                    qrScanner.launch(opts)
                },
                modifier = Modifier.fillMaxWidth()
            ) {
                Icon(Icons.Default.QrCodeScanner, contentDescription = null)
                Spacer(Modifier.padding(horizontal = 4.dp))
                Text("Scan Pairing QR Code")
            }

            OutlinedTextField(
                value = offerJson,
                onValueChange = { offerJson = it },
                label = { Text("Or Paste Pairing Offer JSON") },
                minLines = 4,
                maxLines = 6,
                modifier = Modifier.fillMaxWidth()
            )

            Button(
                enabled = !busy && offerJson.isNotBlank(),
                onClick = { onPairWithOffer(deviceName, offerJson) },
                modifier = Modifier.fillMaxWidth()
            ) {
                Text(if (busy) "Pairing..." else "Pair With Vault")
            }
        } else {
            Spacer(Modifier.height(4.dp))
            Button(
                enabled = !busy,
                onClick = { onInitVault(deviceName) },
                modifier = Modifier.fillMaxWidth()
            ) {
                Text(if (busy) "Creating..." else "Create Encrypted Vault")
            }
        }
    }
}
