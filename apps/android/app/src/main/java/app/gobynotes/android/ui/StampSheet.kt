package app.gobynotes.android.ui

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.ui.graphics.Color
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.gobynotes.android.editor.NoteEditText
import app.gobynotes.android.editor.ObjectSpan
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.StampFormat
import app.gobynotes.android.format.isoDate
import app.gobynotes.android.format.json
import app.gobynotes.android.format.parseDate
import app.gobynotes.android.format.stampDisplay
import app.gobynotes.android.format.str
import app.gobynotes.android.format.with
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZoneOffset

/** What a tapped date stamp can do: a new date (and time), now or today, the other kind, or a copy as text. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun StampSheet(editor: NoteEditText, span: ObjectSpan, format: StampFormat, dismiss: () -> Unit) {
    val context = LocalContext.current
    val stamp = (span.obj as Obj.Stamp).json
    val kind = stamp.str("kind") ?: "now"
    val date = parseDate(stamp.str("date")) ?: Instant.now()
    val zone = ZoneId.systemDefault()
    val local = date.atZone(zone)
    var picker by remember { mutableStateOf<String?>(null) }
    fun set(kind: String = stamp.str("kind") ?: "now", date: Instant = parseDate(stamp.str("date")) ?: Instant.now()) =
        editor.update(span, stamp.with("kind" to json(kind), "date" to json(isoDate(date))))

    if (picker == null) ModalBottomSheet(dismiss) {
        Text(stampDisplay(date, kind), style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 24.dp, bottom = 8.dp))
        @Composable fun item(label: String, action: () -> Unit) = ListItem(headlineContent = { Text(label) }, colors = ListItemDefaults.colors(containerColor = Color.Transparent), modifier = Modifier.clickable(onClick = action))
        item("Change date…") { picker = "date" }
        if (kind == "now") item("Change time…") { picker = "time" }
        item(if (kind == "now") "Set to now" else "Set to today") { set(date = Instant.now()); dismiss() }
        HorizontalDivider()
        item(if (kind == "now") "Change to :today (date only)" else "Change to :now (date and time)") { set(kind = if (kind == "now") "today" else "now"); dismiss() }
        item("Copy as text") {
            context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Date", "[" + format.string(date, kind) + "]"))
            dismiss()
        }
        Box(Modifier.padding(bottom = 24.dp))
    }
    when (picker) {
        "date" -> {
            // The picker works in UTC midnights; the stamp keeps its time of day.
            val state = rememberDatePickerState(local.toLocalDate().atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli())
            DatePickerDialog(dismiss, confirmButton = {
                TextButton({
                    state.selectedDateMillis?.let { ms ->
                        val day = Instant.ofEpochMilli(ms).atZone(ZoneOffset.UTC).toLocalDate()
                        set(date = local.with(day).toInstant())
                    }
                    dismiss()
                }) { Text("OK") }
            }, dismissButton = {
                TextButton({ set(date = if (kind == "now") Instant.now() else LocalDate.now().atTime(local.toLocalTime()).atZone(zone).toInstant()); dismiss() }) {
                    Text(if (kind == "now") "Now" else "Today")
                }
            }) { DatePicker(state) }
        }
        "time" -> {
            val state = rememberTimePickerState(local.hour, local.minute)
            AlertDialog(dismiss, title = { Text("Time") }, text = { TimePicker(state) },
                confirmButton = { TextButton({ set(date = local.with(LocalTime.of(state.hour, state.minute)).toInstant()); dismiss() }) { Text("OK") } },
                dismissButton = { TextButton({ set(date = Instant.now()); dismiss() }) { Text("Now") } })
        }
    }
}
