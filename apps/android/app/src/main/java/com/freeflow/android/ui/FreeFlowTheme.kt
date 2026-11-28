package com.freeflow.android.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

private val ObsidianMintScheme = darkColorScheme(
    primary = Color(0xFF10B981),
    onPrimary = Color(0xFF09090B),
    secondary = Color(0xFF34D399),
    background = Color(0xFF09090B),
    surface = Color(0xFF121215),
    surfaceVariant = Color(0xFF18181D),
    outline = Color(0xFF27272A),
    onBackground = Color(0xFFF4F4F5),
    onSurface = Color(0xFFF4F4F5),
    onSurfaceVariant = Color(0xFFA1A1AA),
    error = Color(0xFFF43F5E)
)

@Composable
fun FreeFlowTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = ObsidianMintScheme,
        content = content
    )
}
