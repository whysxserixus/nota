package com.nota.mobile

import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.media.AudioManager
import android.net.wifi.WifiManager
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.support.v4.media.MediaMetadataCompat
import android.support.v4.media.session.MediaSessionCompat
import android.support.v4.media.session.PlaybackStateCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.ProcessLifecycleOwner
import java.util.concurrent.Executors

/** Keeps the process alive while Spotify plays on the phone or while sign-in continues in the browser; the
    notification and headset buttons. */
class SpotifyService : Service() {
    companion object {
        private const val CHANNEL = "spotify"
        private const val NOTIFICATION = 7
        private const val PREVIOUS = "com.nota.mobile.spotify.PREVIOUS"
        private const val TOGGLE = "com.nota.mobile.spotify.TOGGLE"
        private const val NEXT = "com.nota.mobile.spotify.NEXT"
        private const val STOP = "com.nota.mobile.spotify.STOP"
        /** After this many minutes of pause the service and the player are closed. */
        private const val IDLE_MINUTES = 20
        private var running = false
        /** A stop was requested while the service was still starting: Android punishes with a crash if it did
            not manage to show the notification. */
        private var unwanted = false

        fun start(context: Context) {
            unwanted = false
            if (running) return
            try {
                ContextCompat.startForegroundService(context, Intent(context, SpotifyService::class.java))
            } catch (e: IllegalStateException) {
                // Android does not start services from the background: the music may still
                // play, but will not live long.
                SpotifyLog.add("Android не дав запустити службу: ${e.javaClass.simpleName}")
            }
        }

        fun stop(context: Context) {
            if (running) context.stopService(Intent(context, SpotifyService::class.java)) else unwanted = true
        }
    }

    private lateinit var session: MediaSessionCompat
    private lateinit var wake: PowerManager.WakeLock
    private lateinit var wifi: WifiManager.WifiLock
    private val main = Handler(Looper.getMainLooper())
    private val io = Executors.newSingleThreadExecutor()
    private var coverUrl = ""
    private var cover: Bitmap? = null
    private var shown: Any? = null
    private var beats = 0
    private var idle = 0
    private val listener = { update() }
    private val other = { SpotifyPlayer.otherPlayed() }

    private val events = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                AudioManager.ACTION_AUDIO_BECOMING_NOISY -> { SpotifyLog.add("навушники від'єднано"); SpotifyPlayer.pause() }
                Intent.ACTION_SCREEN_OFF -> { SpotifyLog.add("екран згас"); SpotifyPage.keepAwake() }
                Intent.ACTION_SCREEN_ON -> SpotifyLog.add("екран увімкнено, ${SpotifyPlayer.status(context)}")
            }
        }
    }
    private val background = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_PAUSE || event == Lifecycle.Event.ON_STOP) SpotifyPage.keepAwake() }

    private val beat = object : Runnable {
        override fun run() {
            main.postDelayed(this, 10_000)
            SpotifyPlayer.check()
            beats++
            if (SpotifyPlayer.wanted) {
                idle = 0
                if (beats % 6 == 0) SpotifyLog.add(SpotifyPlayer.status(this@SpotifyService))
            } else if (++idle >= IDLE_MINUTES * 6) finish()
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        running = true
        getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel(CHANNEL, "Spotify", NotificationManager.IMPORTANCE_LOW))
        session = MediaSessionCompat(this, "NotaSpotify").apply {
            setCallback(object : MediaSessionCompat.Callback() {
                override fun onPlay() = SpotifyPlayer.resume()
                override fun onPause() = SpotifyPlayer.pause()
                override fun onStop() = SpotifyPlayer.pause()
                override fun onSkipToNext() = SpotifyPlayer.next()
                override fun onSkipToPrevious() = SpotifyPlayer.previous()
                override fun onSeekTo(pos: Long) = SpotifyPlayer.seek(pos / 1000.0)
            })
            isActive = true
        }
        wake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "nota:spotify").apply { setReferenceCounted(false) }
        @Suppress("DEPRECATION")
        wifi = (applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager).createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "nota:spotify").apply { setReferenceCounted(false) }
        ServiceCompat.startForeground(this, NOTIFICATION, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        SpotifyPlayer.listeners.add(listener)
        Player.listeners.add(other)
        val wanted = IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY).apply { addAction(Intent.ACTION_SCREEN_OFF); addAction(Intent.ACTION_SCREEN_ON) }
        ContextCompat.registerReceiver(this, events, wanted, ContextCompat.RECEIVER_NOT_EXPORTED)
        ProcessLifecycleOwner.get().lifecycle.addObserver(background)
        main.postDelayed(beat, 10_000)
        update()
        if (unwanted) stopSelf()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            PREVIOUS -> SpotifyPlayer.previous()
            TOGGLE -> SpotifyPlayer.toggle()
            NEXT -> SpotifyPlayer.next()
            STOP -> finish()
        }
        return START_NOT_STICKY
    }

    private fun finish() {
        SpotifyPlayer.stop()
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        running = false
        main.removeCallbacks(beat)
        SpotifyPlayer.listeners.remove(listener)
        Player.listeners.remove(other)
        ProcessLifecycleOwner.get().lifecycle.removeObserver(background)
        unregisterReceiver(events)
        session.release()
        wake.release()
        wifi.release()
        io.shutdownNow()
        super.onDestroy()
    }

    /** While no music is wanted, the CPU and Wi-Fi may sleep. */
    @SuppressLint("WakelockTimeout")
    private fun update() {
        val playing = SpotifyPlayer.wanted
        if (playing) { wake.acquire(); wifi.acquire() } else { wake.release(); wifi.release() }
        val sounding = SpotifyPlayer.phase == SpotifyPlayer.Phase.Playing
        session.setPlaybackState(
            PlaybackStateCompat.Builder()
                .setActions(
                    PlaybackStateCompat.ACTION_PLAY or PlaybackStateCompat.ACTION_PAUSE or PlaybackStateCompat.ACTION_PLAY_PAUSE or
                        PlaybackStateCompat.ACTION_SKIP_TO_NEXT or PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS or PlaybackStateCompat.ACTION_SEEK_TO,
                )
                .setState(
                    if (sounding) PlaybackStateCompat.STATE_PLAYING else if (playing) PlaybackStateCompat.STATE_BUFFERING else PlaybackStateCompat.STATE_PAUSED,
                    (SpotifyPlayer.position() * 1000).toLong(), if (sounding) 1f else 0f,
                )
                .build(),
        )
        val track = SpotifyPlayer.current
        val now = listOf(track?.optString("videoId"), playing, SpotifyPlayer.duration, coverUrl, cover != null)
        if (now == shown) return
        shown = now
        val url = track?.optString("cover").orEmpty()
        if (url != coverUrl) {
            coverUrl = url
            cover = null
            if (url.isNotEmpty()) io.execute {
                val bitmap = fetchBitmap(url)
                main.post { if (running && url == coverUrl && bitmap != null) { cover = bitmap; update() } }
            }
        }
        session.setMetadata(
            MediaMetadataCompat.Builder()
                .putString(MediaMetadataCompat.METADATA_KEY_TITLE, track?.optString("title").orEmpty())
                .putString(MediaMetadataCompat.METADATA_KEY_ARTIST, track?.optString("artist").orEmpty())
                .putLong(MediaMetadataCompat.METADATA_KEY_DURATION, (SpotifyPlayer.duration * 1000).toLong())
                .putBitmap(MediaMetadataCompat.METADATA_KEY_ALBUM_ART, cover)
                .build(),
        )
        getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification())
    }

    private fun notification() = NotificationCompat.Builder(this, CHANNEL)
        .setSmallIcon(R.drawable.ic_nota)
        .setContentTitle(SpotifyPlayer.current?.optString("title") ?: tr("Вхід у Spotify"))
        .setContentText(SpotifyPlayer.current?.optString("artist") ?: tr("Дозволь доступ у браузері й повертайся"))
        .setLargeIcon(cover)
        .setContentIntent(PendingIntent.getActivity(this, 0, Intent(this, SpotifyActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE))
        .setOngoing(true)
        .setSilent(true)
        .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
        .addAction(android.R.drawable.ic_media_previous, tr("Попередній"), action(PREVIOUS))
        .addAction(if (SpotifyPlayer.wanted) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play, tr("Пауза / відтворення"), action(TOGGLE))
        .addAction(android.R.drawable.ic_media_next, tr("Наступний"), action(NEXT))
        .addAction(R.drawable.ic_close, tr("Зупинити"), action(STOP))
        .setStyle(androidx.media.app.NotificationCompat.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2))
        .build()

    private fun action(name: String): PendingIntent =
        PendingIntent.getService(this, name.hashCode(), Intent(this, SpotifyService::class.java).setAction(name), PendingIntent.FLAG_IMMUTABLE)
}
