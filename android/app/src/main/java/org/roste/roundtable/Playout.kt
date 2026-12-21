package org.roste.roundtable

/** Where a call's sound comes in from the computer. Called from the connection's threads. */
interface Speaker {
    /** Sound to play after what there is. */
    fun play(run: Int, pcm: ByteArray)

    /** Forget what is not played yet: the sound to come is of this run. */
    fun hush(run: Int)
}

/**
 * The sound of a call on its way to the loudspeaker, and how much of it was heard. The loudspeaker
 * is kept going with silence in between, so it is known when the last of the sound was played: the
 * computer opens the microphone only after that. 16-bit samples, one channel.
 */
class Playout : Speaker {
    private class Mark(val at: Long, val samples: Int)

    private var run = 0
    private val queue = ArrayDeque<ByteArray>()

    /** Bytes of the first in the queue that are given out already. */
    private var begun = 0

    /** Samples given out since the loudspeaker was last emptied, silence too, and of this run. */
    private var given = 0L
    private var spoken = 0
    private val marks = ArrayDeque<Mark>()
    private var flush = false

    @Synchronized
    override fun play(run: Int, pcm: ByteArray) {
        if (run < this.run) return
        if (run > this.run) hush(run)
        queue.add(pcm)
    }

    @Synchronized
    override fun hush(run: Int) {
        this.run = run
        spoken = 0
        clear()
    }

    /** The connection is lost: the computer waits for none of it any more. */
    @Synchronized
    fun clear() {
        queue.clear()
        marks.clear()
        begun = 0
        given = 0
        flush = true
    }

    /** All of the sound was played. */
    @get:Synchronized
    val idle get() = queue.isEmpty() && marks.isEmpty()

    /** Fill `out` with what comes next. True if the loudspeaker is to be emptied before it. */
    @Synchronized
    fun next(out: ByteArray): Boolean {
        var at = 0
        while (at < out.size) {
            val first = queue.firstOrNull() ?: break
            val some = minOf(out.size - at, first.size - begun)
            first.copyInto(out, at, begun, begun + some)
            at += some
            begun += some
            if (begun == first.size) {
                queue.removeFirst()
                begun = 0
            }
        }
        if (at > 0) {
            spoken += at / 2
            marks.add(Mark(given + at / 2, spoken))
        }
        out.fill(0, at)
        given += out.size / 2
        return flush.also { flush = false }
    }

    /**
     * The loudspeaker has played this many samples since it was emptied. Gives the run and how much
     * of it that is, when it is more than before.
     */
    @Synchronized
    fun played(samples: Long): Pair<Int, Int>? {
        var last: Mark? = null
        while (marks.firstOrNull()?.let { it.at <= samples } == true) last = marks.removeFirst()
        return last?.let { run to it.samples }
    }
}
