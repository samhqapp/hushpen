package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ime.KeyboardStyle
import com.mandalsuraj.hushpen.ime.PictureHeight
import com.mandalsuraj.hushpen.ime.PictureWidth
import com.mandalsuraj.hushpen.ime.VoiceCanvas
import com.mandalsuraj.hushpen.ime.VoicePicture
import com.mandalsuraj.hushpen.ime.madeUpVoice
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.LocalIos

private val TileShape = RoundedCornerShape(14.dp)

/** Every voice picture at work on a small piece of the keyboard, with a made-up voice. They move only while they are on the screen. */
@Composable
internal fun VoicePictureRow(chosen: VoicePicture, onPick: (VoicePicture) -> Unit) {
    var seen by remember { mutableStateOf(false) }
    ListRow("Voice Picture", detail = "Moves in the keyboard while you speak", below = {
        Column(
            Modifier.padding(top = 12.dp, bottom = 4.dp).selectableGroup().onGloballyPositioned { seen = !it.boundsInWindow().isEmpty },
            Arrangement.spacedBy(14.dp),
        ) {
            VoicePicture.entries.chunked(2).forEach { pair ->
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
                    pair.forEach { Tile(it, it == chosen, seen, Modifier.weight(1f)) { onPick(it) } }
                    if (pair.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        }
    })
}

@Composable
private fun Tile(picture: VoicePicture, chosen: Boolean, moving: Boolean, modifier: Modifier, onPick: () -> Unit) {
    val ios = LocalIos.current
    val style = if (ios.dark) KeyboardStyle.Dark else KeyboardStyle.Light
    Column(
        modifier.clip(TileShape).selectable(chosen, role = Role.RadioButton, onClick = onPick),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.fillMaxWidth().height(56.dp).clip(TileShape).background(style.board).border(if (chosen) 2.dp else 1.dp, if (chosen) ios.tint else ios.separator, TileShape),
            contentAlignment = Alignment.Center,
        ) {
            val room = if (picture.behind) Modifier.fillMaxSize() else Modifier.fillMaxWidth(PictureWidth).fillMaxHeight(PictureHeight)
            VoiceCanvas(picture, style.voice, room, moving) { madeUpVoice(it) }
        }
        Row(Modifier.padding(vertical = 7.dp), Arrangement.spacedBy(5.dp), Alignment.CenterVertically) {
            if (chosen) Icon(painterResource(R.drawable.f7_checkmark_bold), contentDescription = null, tint = ios.tint, modifier = Modifier.size(13.dp))
            Text(picture.label, color = if (chosen) ios.tint else ios.label, fontSize = 15.sp, lineHeight = 20.sp)
        }
    }
}
