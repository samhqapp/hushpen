package com.mandalsuraj.hushpen.screens

import androidx.compose.runtime.Composable
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.ListScreen

@Composable
fun Placeholder(screen: Screen, onBack: () -> Unit) {
    ListScreen(title = screen.title, onBack = onBack) {
        GroupFooter("${screen.title} is coming in the next build.")
    }
}
