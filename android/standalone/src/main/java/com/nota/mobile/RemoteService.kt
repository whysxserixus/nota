package com.nota.mobile

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.IBinder
import android.support.v4.media.MediaMetadataCompat
import android.support.v4.media.session.MediaSessionCompat
import android.support.v4.media.session.PlaybackStateCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.media.VolumeProviderCompat
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors

class RemoteService : Service() {
    companion object {
        private const val CHANNEL = "remote"
        private const val NOTIFICATION = 2
        private const val ACTION_PREVIOUS = "com.nota.mobile.remote.PREVIOUS"
        private const val ACTION_TOGGLE = "com.nota.mobile.remote.TOGGLE"
        private const val ACTION_NEXT = "com.nota.mobile.remote.NEXT"
        private const val STEP = 5

        fun start(context: Context) {
            ContextCompat.startForegroundService(context, Intent(context, RemoteService::class.java))
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, RemoteService::class.java))
        }
    }

    private lateinit var session: MediaSessionCompat
    private lateinit var volume: VolumeProviderCompat
    private val io = Executors.newSingleThreadExecutor()
    private var coverUrl = ""
    private var cover: Bitmap? = null
    private var shown = ""
    private val listener = { update() }

    private val backend get() = Backends.active as? RemoteBackend

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, tr("Керування ПК"), NotificationManager.IMPORTANCE_LOW),
        )
        volume = object : VolumeProviderCompat(VOLUME_CONTROL_ABSOLUTE, 100, UiState.volume) {
            override fun onSetVolumeTo(value: Int) = setVolume(value)
            override fun onAdjustVolume(direction: Int) {
                if (direction != 0) setVolume(currentVolume + direction * STEP)
            }
        }
        session = MediaSessionCompat(this, "NotaRemote").apply {
            setCallback(object : MediaSessionCompat.Callback() {
                override fun onPlay() = control("toggle")
                override fun onPause() = control("toggle")
                override fun onSkipToNext() = control("next")
                override fun onSkipToPrevious() = control("previous")
            })
            setPlaybackToRemote(volume)
            isActive = true
        }
        ServiceCompat.startForeground(this, NOTIFICATION, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        backend?.listeners?.add(listener)
        LyricNotification.start(this, listener)
        update()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_PREVIOUS -> control("previous")
            ACTION_TOGGLE -> control("toggle")
            ACTION_NEXT -> control("next")
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        backend?.listeners?.remove(listener)
        LyricNotification.stop(listener)
        session.release()
        NotaWidget.idle(this)
        io.shutdownNow()
        super.onDestroy()
    }

    private fun control(action: String) {
        backend?.control(action)
    }

    private fun setVolume(value: Int) {
        val next = value.coerceIn(0, 100)
        volume.currentVolume = next
        UiState.volume = next
        UiState.volumeHintAt = System.currentTimeMillis()
        backend?.control("volume", next.toDouble())
    }

    private fun update() {
        val track = UiState.track
        val playing = UiState.playing
        volume.currentVolume = UiState.volume
        session.setPlaybackState(
            PlaybackStateCompat.Builder()
                .setActions(
                    PlaybackStateCompat.ACTION_PLAY or PlaybackStateCompat.ACTION_PAUSE or PlaybackStateCompat.ACTION_PLAY_PAUSE or
                        PlaybackStateCompat.ACTION_SKIP_TO_NEXT or PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS,
                )
                .setState(if (playing) PlaybackStateCompat.STATE_PLAYING else PlaybackStateCompat.STATE_PAUSED, UiState.displayedPositionMs(), if (playing) 1f else 0f)
                .build(),
        )
        val url = track?.cover.orEmpty()
        if (url != coverUrl) {
            coverUrl = url
            cover = null
            if (url.isNotEmpty()) io.execute {
                val bitmap = fetchBitmap(sized(url, 256))
                ContextCompat.getMainExecutor(this).execute {
                    if (url == coverUrl) {
                        cover = bitmap
                        shown = ""
                        update()
                    }
                }
            }
        }
        val line = LyricNotification.line
        val signature = "${track?.videoId}|$playing|${cover != null}|${UiState.durationMs}|$line"
        if (signature == shown) return
        shown = signature
        session.setMetadata(
            MediaMetadataCompat.Builder()
                .putString(MediaMetadataCompat.METADATA_KEY_TITLE, track?.title.orEmpty())
                .putString(MediaMetadataCompat.METADATA_KEY_ARTIST, line ?: track?.artist.orEmpty())
                .putLong(MediaMetadataCompat.METADATA_KEY_DURATION, UiState.durationMs)
                .putBitmap(MediaMetadataCompat.METADATA_KEY_ALBUM_ART, cover)
                .build(),
        )
        getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification())
        NotaWidget.show(this, track?.title.orEmpty(), track?.artist.orEmpty(), line, playing, cover, action(ACTION_PREVIOUS), action(ACTION_TOGGLE), action(ACTION_NEXT))
    }

    private fun notification() = NotificationCompat.Builder(this, CHANNEL)
        .setSmallIcon(R.drawable.ic_nota)
        .setContentTitle(UiState.track?.title ?: tr("Nota – керування ПК"))
        .setContentText(UiState.track?.artist ?: tr("Кнопки гучності керують ПК"))
        .setSubText(tr("на ПК"))
        .setLargeIcon(cover)
        .setContentIntent(
            PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE),
        )
        .setOngoing(true)
        .setSilent(true)
        .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
        .addAction(android.R.drawable.ic_media_previous, tr("Попередній"), action(ACTION_PREVIOUS))
        .addAction(
            if (UiState.playing) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play,
            tr("Пауза / відтворення"),
            action(ACTION_TOGGLE),
        )
        .addAction(android.R.drawable.ic_media_next, tr("Наступний"), action(ACTION_NEXT))
        .setStyle(androidx.media.app.NotificationCompat.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2))
        .build()

    private fun action(name: String): PendingIntent =
        PendingIntent.getService(this, name.hashCode(), Intent(this, RemoteService::class.java).setAction(name), PendingIntent.FLAG_IMMUTABLE)
}

internal fun fetchBitmap(url: String): Bitmap? = try {
    val connection = URL(url).openConnection() as HttpURLConnection
    connection.connectTimeout = 4000
    connection.readTimeout = 6000
    try {
        connection.inputStream.use { BitmapFactory.decodeStream(it) }
    } finally {
        connection.disconnect()
    }
} catch (_: Exception) {
    Downloads.savedCover(url)
}
