package com.mandalsuraj.hushpen.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

enum class WidthClass { Compact, Medium, Expanded }

val LocalWidthClass = staticCompositionLocalOf { WidthClass.Compact }

val ContentMaxWidth = 720.dp

fun widthClass(width: Dp): WidthClass = when {
    width < 600.dp -> WidthClass.Compact
    width < 840.dp -> WidthClass.Medium
    else -> WidthClass.Expanded
}

@Immutable
data class RailItem(val label: String, val icon: Int, val selected: Boolean, val onClick: () -> Unit)

@Composable
fun AdaptiveFrame(rail: List<RailItem>, content: @Composable () -> Unit) {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val size = widthClass(maxWidth)
        CompositionLocalProvider(LocalWidthClass provides size) {
            if (size == WidthClass.Compact) {
                content()
            } else {
                Row(Modifier.fillMaxSize()) {
                    NavigationRail(Modifier.fillMaxHeight(), containerColor = LocalSurfaces.current.page) {
                        Spacer(Modifier.height(12.dp))
                        rail.forEach { item ->
                            NavigationRailItem(
                                selected = item.selected,
                                onClick = item.onClick,
                                icon = { Icon(painterResource(item.icon), contentDescription = null) },
                                label = { Text(item.label) },
                            )
                        }
                    }
                    Box(Modifier.weight(1f).fillMaxHeight()) { content() }
                }
            }
        }
    }
}
