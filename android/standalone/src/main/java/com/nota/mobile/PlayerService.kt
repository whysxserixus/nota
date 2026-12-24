package com.nota.mobile

import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.BroadcastReceiver
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioManager
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.net.wifi.WifiManager
import android.os.IBinder
import android.os.PowerManager
import android.support.v4.media.MediaMetadataCompat
import android.support.v4.media.session.MediaSessionCompat
import android.support.v4.media.session.PlaybackStateCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import java.util.concurrent.Executors

class PlayerService : Service() {
    companion object {
        private const val CHANNEL = "player"
        private const val NOTIFICATION = 1
        private const val ACTION_PREVIOUS = "com.nota.mobile.PREVIOUS"
        private const val ACTION_TOGGLE = "com.nota.mobile.TOGGLE"
        private const val ACTION_NEXT = "com.nota.mobile.NEXT"
        private const val ACTION_STOP = "com.nota.mobile.STOP"

        fun start(context: Context) {
            ContextCompat.startForegroundService(context, Intent(context, PlayerService::class.java))
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, PlayerService::class.java))
        }
    }

    private lateinit var session: MediaSessionCompat
    private var wake: PowerManager.WakeLock? = null
    private var wifi: WifiManager.WifiLock? = null
    private val io = Executors.newSingleThreadExecutor()
    private var coverUrl = ""
    private var cover: Bitmap? = null
    private var shownId = ""
    private var shownPlaying: Boolean? = null
    private var shownLine: String? = null
    private val listener = { update() }

    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY && Player.wanted) {
                Player.pause(now = true)
                AuxResume.pausedByUnplug()
            }
        }
    }
    private val devices by lazy { AuxResume.callback(this) { Player.resume() } }

    override fun onBind(intent: Intent?): IBinder? = null

    @SuppressLint("WakelockTimeout")
    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, tr("Відтворення"), NotificationManager.IMPORTANCE_LOW),
        )
        session = MediaSessionCompat(this, "NotaMobile").apply {
            setCallback(object : MediaSessionCompat.Callback() {
                override fun onPlay() = Player.resume()
                override fun onPause() = Player.pause()
                override fun onSkipToNext() = Player.next()
                override fun onSkipToPrevious() = Player.previous()
                override fun onSeekTo(pos: Long) = Player.control("seek", pos / 1000.0)
            })
            isActive = true
        }
        wake = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "nota:player")
            .apply { acquire() }
        @Suppress("DEPRECATION")
        wifi = (applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager)
            .createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "nota:player")
            .apply { acquire() }
        ServiceCompat.startForeground(this, NOTIFICATION, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        Player.listeners.add(listener)
        ContextCompat.registerReceiver(this, noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), ContextCompat.RECEIVER_NOT_EXPORTED)
        AuxResume.register(this, devices)
        LyricNotification.start(this, listener)
        update()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            Intent.ACTION_MEDIA_BUTTON -> {
                // The process might not have existed: the queue and the engine are brought
                // up here, without a screen.
                if (Backends.active == null) Backends.obtain("local") { LocalBackend(applicationContext) }
                androidx.media.session.MediaButtonReceiver.handleIntent(session, intent)
            }
            ACTION_PREVIOUS -> Player.previous()
            ACTION_TOGGLE -> Player.control("toggle", null)
            ACTION_NEXT -> Player.next()
            ACTION_STOP -> {
                Player.pause()
                ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
                stopSelf()
            }
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        Player.listeners.remove(listener)
        unregisterReceiver(noisy)
        AuxResume.unregister(this, devices)
        LyricNotification.stop(listener)
        session.release()
        NotaWidget.idle(this)
        wake?.takeIf { it.isHeld }?.release()
        wifi?.takeIf { it.isHeld }?.release()
        io.shutdownNow()
        super.onDestroy()
    }

    private fun update() {
        val track = Player.current
        val state = Player.playerState()
        // While a track loads the button is "pause": the car and the headphones see that the music
        // is already on.
        val playing = Player.wanted
        val position = (state.optDouble("position", 0.0) * 1000).toLong()
        val duration = (state.optDouble("duration", 0.0) * 1000).toLong()
        session.setPlaybackState(
            PlaybackStateCompat.Builder()
                .setActions(
                    PlaybackStateCompat.ACTION_PLAY or PlaybackStateCompat.ACTION_PAUSE or PlaybackStateCompat.ACTION_PLAY_PAUSE or
                        PlaybackStateCompat.ACTION_SKIP_TO_NEXT or PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS or PlaybackStateCompat.ACTION_SEEK_TO,
                )
                .setState(
                    if (Player.playing) PlaybackStateCompat.STATE_PLAYING else if (playing) PlaybackStateCompat.STATE_BUFFERING else PlaybackStateCompat.STATE_PAUSED,
                    position, if (Player.playing) 1f else 0f,
                )
                .build(),
        )
        val id = track?.let { Player.id(it) }.orEmpty()
        val line = LyricNotification.line
        if (id == shownId && playing == shownPlaying && line == shownLine) return
        shownLine = line
        shownId = id
        shownPlaying = playing
        val coverOf = track?.optString("cover").orEmpty()
        if (track != null && coverOf != coverUrl) {
            coverUrl = coverOf
            val url = coverOf
            io.execute {
                val bitmap = fetchBitmap(url)
                ContextCompat.getMainExecutor(this).execute {
                    if (url == coverUrl) {
                        cover = bitmap
                        shownPlaying = null
                        update()
                    }
                }
            }
        }
        session.setMetadata(
            MediaMetadataCompat.Builder()
                .putString(MediaMetadataCompat.METADATA_KEY_TITLE, track?.optString("title").orEmpty())
                .putString(MediaMetadataCompat.METADATA_KEY_ARTIST, line ?: track?.optString("artist").orEmpty())
                .putLong(MediaMetadataCompat.METADATA_KEY_DURATION, duration)
                .putBitmap(MediaMetadataCompat.METADATA_KEY_ALBUM_ART, cover)
                .build(),
        )
        getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification())
        NotaWidget.show(
            this, track?.optString("title").orEmpty(), track?.optString("artist").orEmpty(), line, playing, cover,
            action(ACTION_PREVIOUS), action(ACTION_TOGGLE), action(ACTION_NEXT),
        )
    }

    private fun notification() = NotificationCompat.Builder(this, CHANNEL)
        .setSmallIcon(R.drawable.ic_nota)
        .setContentTitle(Player.current?.optString("title") ?: "Nota")
        .setContentText(Player.current?.optString("artist") ?: tr("Нічого не грає"))
        .setLargeIcon(cover)
        .setContentIntent(
            PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE),
        )
        .setOngoing(true)
        .setSilent(true)
        .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
        .addAction(android.R.drawable.ic_media_previous, tr("Попередній"), action(ACTION_PREVIOUS))
        .addAction(
            if (Player.wanted) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play,
            tr("Пауза / відтворення"),
            action(ACTION_TOGGLE),
        )
        .addAction(android.R.drawable.ic_media_next, tr("Наступний"), action(ACTION_NEXT))
        .addAction(R.drawable.ic_close, tr("Зупинити"), action(ACTION_STOP))
        .setStyle(androidx.media.app.NotificationCompat.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2))
        .build()

    private fun action(name: String): PendingIntent =
        PendingIntent.getService(this, name.hashCode(), Intent(this, PlayerService::class.java).setAction(name), PendingIntent.FLAG_IMMUTABLE)
}
