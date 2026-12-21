package org.roste.roundtable

import android.Manifest
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.AudioTrack
import android.media.MediaRecorder
import android.os.Process
import androidx.annotation.RequiresPermission
import kotlin.concurrent.thread

private const val HEARD_RATE = 16_000
private const val SPOKEN_RATE = 24_000

private val SPEECH: AudioAttributes = AudioAttributes.Builder()
    .setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
    .build()

private fun format(rate: Int, channel: Int) =
    AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(rate).setChannelMask(channel).build()

/**
 * The phone's microphone and loudspeaker in a call, each on a thread of its own from `start` to
 * `stop`. What the microphone hears goes to `heard` only while the computer has it open.
 */
class Sound(
    context: Context,
    private val playout: Playout,
    private val muted: () -> Boolean,
    private val open: () -> Boolean,
    private val heard: (ByteArray) -> Unit,
    private val played: (run: Int, samples: Int) -> Unit,
    /** Another app has the sound for now, such as a phone call; then false once it is back. */
    private val interrupted: (Boolean) -> Unit,
) {
    private val audio = context.getSystemService(AudioManager::class.java)
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
        .setAudioAttributes(SPEECH)
        .setOnAudioFocusChangeListener { interrupted(it < 0) }
        .build()

    @Volatile private var on = false
    private val threads = ArrayList<Thread>()

    /** False if Android gives no microphone. */
    @RequiresPermission(Manifest.permission.RECORD_AUDIO)
    fun start(): Boolean {
        val least = AudioRecord.getMinBufferSize(HEARD_RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
        val mic = AudioRecord.Builder()
            // Takes out what the loudspeaker plays, and noise.
            .setAudioSource(MediaRecorder.AudioSource.VOICE_COMMUNICATION)
            .setAudioFormat(format(HEARD_RATE, AudioFormat.CHANNEL_IN_MONO))
            .setBufferSizeInBytes(maxOf(least, HEARD_RATE / 2))
            .build()
        if (mic.state != AudioRecord.STATE_INITIALIZED) {
            mic.release()
            return false
        }
        audio.requestAudioFocus(focus)
        on = true
        threads += thread(name = "call-mic") { listen(mic) }
        threads += thread(name = "call-speaker") { speak() }
        return true
    }

    fun stop() {
        on = false
        threads.forEach { it.join(1_000) }
        threads.clear()
        audio.abandonAudioFocusRequest(focus)
    }

    private fun listen(mic: AudioRecord) {
        Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
        val block = ByteArray(HEARD_RATE / 25 * 2)
        try {
            while (on) {
                // Muted, the microphone is let go of, and Android's sign for it goes out.
                val going = mic.recordingState == AudioRecord.RECORDSTATE_RECORDING
                if (muted()) {
                    if (going) mic.stop()
                    Thread.sleep(50)
                    continue
                }
                if (!going) mic.startRecording()
                val got = mic.read(block, 0, block.size)
                // Read all the time, so nothing from before it was open is sent.
                if (got <= 0) Thread.sleep(50) else if (open()) heard(block.copyOf(got))
            }
        } finally {
            mic.release()
        }
    }

    private fun speak() {
        Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
        val least = AudioTrack.getMinBufferSize(SPOKEN_RATE, AudioFormat.CHANNEL_OUT_MONO, AudioFormat.ENCODING_PCM_16BIT)
        val track = AudioTrack.Builder()
            .setAudioAttributes(SPEECH)
            .setAudioFormat(format(SPOKEN_RATE, AudioFormat.CHANNEL_OUT_MONO))
            .setBufferSizeInBytes(maxOf(least, SPOKEN_RATE / 5))
            .build()
        val block = ByteArray(SPOKEN_RATE / 50 * 2)
        try {
            track.play()
            while (on) {
                if (playout.next(block)) {
                    track.pause()
                    track.flush()
                    track.play()
                }
                // Waits for room, which is what keeps this loop in time.
                if (track.write(block, 0, block.size) < 0) Thread.sleep(20)
                val head = track.playbackHeadPosition.toLong() and 0xFFFF_FFFFL
                playout.played(head)?.let { (run, samples) -> played(run, samples) }
            }
        } finally {
            track.release()
        }
    }
}
