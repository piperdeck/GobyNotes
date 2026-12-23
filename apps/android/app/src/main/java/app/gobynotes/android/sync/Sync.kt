package app.gobynotes.android.sync

import android.content.Context
import android.os.Build
import android.provider.Settings
import android.util.Log
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import app.gobynotes.android.AppSettings
import app.gobynotes.android.Library
import app.gobynotes.android.Prefs
import app.gobynotes.android.ui.words
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import uniffi.goby_core.SyncEvent
import uniffi.goby_core.FoundServer
import uniffi.goby_core.Me
import uniffi.goby_core.NoteEntry
import uniffi.goby_core.Peer
import uniffi.goby_core.Plan
import uniffi.goby_core.Profile
import uniffi.goby_core.TextRange
import uniffi.goby_core.Server
import uniffi.goby_core.SyncStatus
import uniffi.goby_core.SyncClient
import uniffi.goby_core.SyncFailure
import uniffi.goby_core.startSync
import java.io.File
import java.time.Instant
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit

/**
 * This device's account on a Goby Server and its sync (specs/features/sync.md), on the Rust core's
 * (`SyncClient`): signing in and out, the state Settings ▸ Sync shows, presence, pausing and the synced settings.
 * Android can't hold a connection in the background: it syncs while the app runs, catches up when it comes back, and
 * otherwise at most every 15 minutes ([SyncWorker]).
 */
object Sync {
    data class Account(val server: String, val serverName: String, val username: String, val deviceId: String, val deviceName: String)

    /** A sign-in waiting for the person to say what the first sync should do. */
    class Pending(val account: Account, internal val server: Server, val plan: Plan)

    private lateinit var context: Context
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    val account = MutableStateFlow<Account?>(null)
    val status = MutableStateFlow<SyncStatus>(SyncStatus.Offline)
    val lastSynced = MutableStateFlow<Instant?>(null)
    val lastError = MutableStateFlow<String?>(null)
    /** The notes on the server, by ID (upper case), with this person's role in each and its owner. */
    val notes = MutableStateFlow<Map<String, NoteEntry>>(emptyMap())
    /** Who else is in each note. */
    val peers = MutableStateFlow<Map<String, List<Peer>>>(emptyMap())
    val profile = MutableStateFlow<Profile?>(null)
    val me = MutableStateFlow<Me?>(null)
    val paused = MutableStateFlow<Set<String>>(emptySet())
    /** Profile photos fetched so far, by their path. */
    val photos = MutableStateFlow<Map<String, ByteArray>>(emptyMap())

    /** The API, signed in as this device. */
    @Volatile var server: Server? = null
        private set
    private var client = CompletableDeferred<SyncClient>()

    /** Each open editor's save, run before a change from elsewhere goes into its note. */
    val flushers = ConcurrentHashMap<String, () -> Unit>()

    private val prefs get() = context.getSharedPreferences("sync", Context.MODE_PRIVATE)
    private val tokens by lazy { TokenStore(context) }
    private val passwords by lazy { TokenStore(context, "sync-password") }

    /** What the last sign-in used, to fill the form in with. Signing out keeps them. */
    val lastAddress get() = prefs.getString("lastAddress", null) ?: ""
    val lastUsername get() = prefs.getString("lastUsername", null) ?: ""

    /** The password that last signed `username` in to `server`: never one of another server's or person's. */
    fun savedPassword(server: String, username: String): String? =
        if (server == lastAddress && username.trim().equals(lastUsername, ignoreCase = true)) passwords.token else null

    private fun remember(server: String, username: String, password: String) {
        prefs.edit().putString("lastAddress", server).putString("lastUsername", username).apply()
        passwords.token = password
    }

    val deviceName: String
        get() = Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL
    private val appVersion: String
        get() = runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() ?: "dev"

    /** At launch: picks up where the last run left off, if this device is signed in. */
    fun init(context: Context) {
        if (::context.isInitialized) return
        this.context = context.applicationContext
        // Before anything reaches a server: looking one up and signing in check its certificate too.
        Tls.start(context)
        val saved = prefs.getString("account", null)?.let(::decode) ?: return
        val token = tokens.token
        if (token == null) {
            account.value = saved
            status.value = SyncStatus.Failed("Signed out. Sign in again to keep syncing.")
            return
        }
        start(saved, token)
    }

    private fun encode(a: Account) = JsonObject(mapOf("server" to a.server, "serverName" to a.serverName, "username" to a.username,
        "deviceId" to a.deviceId, "deviceName" to a.deviceName).mapValues { JsonPrimitive(it.value) }).toString()
    private fun decode(text: String) = runCatching {
        val o = Json.parseToJsonElement(text).jsonObject
        fun s(k: String) = (o[k] as JsonPrimitive).content
        Account(s("server"), s("serverName"), s("username"), s("deviceId"), s("deviceName"))
    }.getOrNull()

    private fun settings(): AppSettings = runBlocking { Prefs.settings(context).first() }

    private fun host() = LibraryHost(
        Library.shared, ::received,
        settings = { SyncedSettings.json(settings()).toString() },
        applySettings = { json -> runBlocking { Prefs.update(context) { SyncedSettings.apply(Json.parseToJsonElement(json).jsonObject) } } },
        flush = { id -> flushers[id]?.let { save -> runBlocking(Dispatchers.Main) { save() } } },
        arriving = { note -> settings().let { LibraryHost.arrived(note, it.defaultColor, it.defaultFontSize) } },
    )

    private fun received(event: SyncEvent) {
        when (event) {
            is SyncEvent.Status -> {
                lastSynced.value = event.lastSynced?.let { Instant.ofEpochSecond(it) }
                lastError.value = event.lastError
                status.value = event.status
            }
            is SyncEvent.Peers -> peers.value = if (event.peers.isEmpty()) peers.value - event.note else peers.value + (event.note to event.peers)
            is SyncEvent.Profile -> profile.value = event.profile
            is SyncEvent.Notes -> notes.value = event.notes.associateBy { it.id.uppercase() }
        }
    }

    // Signing in

    /** Looks for a server at a typed address (spec, "Connecting", step 3). */
    suspend fun lookUp(typed: String): FoundServer = uniffi.goby_core.lookUp(typed)

    /** Signs in (or joins with an invite: its code and the display name) and works out what the first sync would do.
     * Nothing changes on this device until [begin]. */
    suspend fun signIn(found: FoundServer, username: String, password: String, invite: Pair<String, String>? = null): Pending {
        val server = Server(found.address, null)
        val signed = if (invite != null) server.acceptInvite(invite.first, username, invite.second, password, deviceName, "Android", appVersion)
            else server.signIn(username, password, deviceName, "Android", appVersion)
        val plan = try { server.plan(Library.shared.notes.value.keys.toList()) } catch (e: SyncFailure) {
            // Not signed in after all (a temporary password, say): the new device token goes.
            runCatching { server.signOut("current") }
            throw e
        }
        remember(found.address, username, password)
        return Pending(Account(found.address, found.info.name, signed.user.profile.username, signed.device.id, signed.device.name), server, plan)
    }

    /** Replaces the temporary password an admin gave with the person's own, after [signIn] failed with
     * `password_change_required`. The device it signs in to do that is signed out again. */
    suspend fun replaceTemporaryPassword(found: FoundServer, username: String, current: String, new: String) {
        val server = Server(found.address, null)
        server.signIn(username, current, deviceName, "Android", appVersion)
        try { server.changePassword(current, new) } finally { runCatching { server.signOut("current") } }
    }

    /** The person said no to the first sync: the new device token goes. */
    fun cancel(pending: Pending) { scope.launch { runCatching { pending.server.signOut("current") } } }

    /** The first sync (spec, "Connecting", steps 4 and 5): backs up the notes, then uploads and downloads. `replace`
     * starts this device afresh with the server's notes. */
    fun begin(pending: Pending, replace: Boolean) {
        val library = Library.shared
        val stamp = LocalDateTime.now().format(DateTimeFormatter.ofPattern("yyyy-MM-dd HH.mm.ss"))
        library.notesDir.copyRecursively(File(library.notesDir.parentFile, "Backups/Notes $stamp"))
        if (replace) for (id in library.notes.value.keys.toList()) library.delete(id, fromSync = true)
        tokens.token = pending.server.token()
        prefs.edit().putString("account", encode(pending.account)).apply()
        start(pending.account, pending.server.token()!!)
    }

    // The connection

    private fun start(account: Account, token: String) {
        this.account.value = account
        Tls.start(context)
        val server = Server(account.server, token)
        this.server = server
        status.value = SyncStatus.Connecting
        val ready = CompletableDeferred<SyncClient>().also { client = it }
        // Saves made while it starts wait for it.
        Library.shared.changed = { id -> scope.launch { runCatching { ready.await().noteChanged(id) }.onFailure { Log.w("Goby", "Note $id not synced", it) } } }
        scope.launch {
            val c = try { startSync(host(), Library.shared.core, server, account.username, account.deviceId) } catch (e: SyncFailure) {
                lastError.value = e.words()
                status.value = SyncStatus.Offline
                return@launch
            }
            ready.complete(c)
            paused.value = c.paused().toSet()
            notes.value = c.notes().associateBy { it.id.uppercase() }
            refreshAccount()
        }
        SyncWorker.schedule(context)
    }

    /** Catches up now (Sync Now, coming back to the app). */
    fun syncNow() {
        if (account.value == null || !client.isCompleted) return
        scope.launch { client.await().syncNow(); refreshAccount() }
    }

    /** For the background worker: catches up, then gives the documents a moment to arrive. */
    internal suspend fun catchUp() {
        val c = if (account.value != null) client.await() else return
        c.syncNow()
        delay(5_000)
    }

    // Presence and pausing

    /** This device is in the note, with its cursors and selections at these UTF-16 ranges of its saved text. */
    fun present(note: String, ranges: List<IntRange>) {
        if (!client.isCompleted) return
        client.getCompleted().present(note, ranges.map { TextRange(it.first.toUInt(), (it.last - it.first + 1).toUInt()) })
    }

    fun leave(note: String) {
        if (!client.isCompleted) return
        scope.launch { client.await().leave(note) }
    }

    /** Pauses or resumes syncing a note on this device. While paused, others just see this device leave it. */
    fun setPaused(note: String, pause: Boolean) {
        scope.launch {
            val c = client.await()
            runCatching { c.setPaused(note, pause) }.onFailure { lastError.value = it.words() }
            paused.value = c.paused().toSet()
        }
    }

    /** The person changed settings here: the synced ones that changed go up (format/Settings.md). */
    fun settingsChanged(old: AppSettings, new: AppSettings) {
        val changes = SyncedSettings.changes(old, new)
        if (changes.isEmpty() || !client.isCompleted) return
        scope.launch { runCatching { client.await().settingsChanged(changes.toString()) } }
    }

    // The account

    suspend fun refreshAccount() {
        val me = runCatching { server?.me() }.getOrNull() ?: return
        this.me.value = me
        profile.value = me.profile
    }

    suspend fun changePassword(current: String, new: String) {
        val server = server ?: return
        val account = account.value ?: return
        server.changePassword(current, new)
        remember(account.server, account.username, new)
    }

    suspend fun renameDevice(name: String) {
        server?.renameDevice(name)
        val renamed = account.value?.copy(deviceName = name) ?: return
        account.value = renamed
        prefs.edit().putString("account", encode(renamed)).apply()
    }

    /** A profile's photo, once fetched; asks for it the first time. */
    fun photo(profile: Profile): ByteArray? {
        val path = profile.photo ?: return null
        photos.value[path]?.let { return it }
        scope.launch { runCatching { server?.data(path) }.getOrNull()?.let { photos.value = photos.value + (path to it) } }
        return null
    }

    /** Notes shared with this person, which signing out removes from this device. */
    val sharedNoteCount get() = notes.value.values.count { it.role != "owner" }

    /** Keeps every note this person owns, removes the ones shared with them, and revokes this device's token
     * (spec, "Signing out"). */
    fun signOut() {
        val c = client
        Library.shared.changed = null
        scope.launch { if (c.isCompleted) c.await().signOut() else runCatching { server?.signOut("current") } }
        WorkManager.getInstance(context).cancelUniqueWork(SyncWorker.NAME)
        tokens.token = null
        prefs.edit().remove("account").apply()
        client = CompletableDeferred()
        server = null
        account.value = null
        status.value = SyncStatus.Offline
        lastSynced.value = null; lastError.value = null; profile.value = null; me.value = null
        notes.value = emptyMap(); peers.value = emptyMap(); paused.value = emptySet()
    }
}

/** Catches up in the background, at most every 15 minutes, when there's a network. */
class SyncWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        Library.init(applicationContext)
        Sync.init(applicationContext)
        Sync.catchUp()
        return Result.success()
    }

    companion object {
        const val NAME = "sync"

        fun schedule(context: Context) {
            val request = PeriodicWorkRequestBuilder<SyncWorker>(15, TimeUnit.MINUTES)
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()).build()
            WorkManager.getInstance(context).enqueueUniquePeriodicWork(NAME, ExistingPeriodicWorkPolicy.KEEP, request)
        }
    }
}
