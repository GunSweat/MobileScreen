package dev.mobilescreen

import android.os.Build
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/** The wire format, described in `protocol.rs` on the PC. */
object Protocol {
    const val PORT = 47600
    const val VIEW_PC = 1
    const val SHARE_PHONE = 2
    private const val MAX_FRAME = 16 * 1024 * 1024
    private const val WINDOW = 2

    class Link(val socket: Socket) {
        val input = DataInputStream(socket.getInputStream().buffered())
        val output = DataOutputStream(socket.getOutputStream().buffered())

        fun close() {
            try {
                socket.close()
            } catch (_: IOException) {
            }
        }
    }

    /** Connects and waits until the PC user accepts. Throws with a message to show. */
    fun connect(socket: Socket, host: String, mode: Int): Link {
        try {
            socket.connect(InetSocketAddress(host, PORT), 5_000)
        } catch (e: IOException) {
            throw IOException("Could not connect to $host. Is MobileScreen running on the PC?")
        }
        socket.tcpNoDelay = true
        // The PC waits up to a minute for Accept, then may ask which screen.
        socket.soTimeout = 180_000
        val link = Link(socket)
        val name = Build.MODEL.take(50).toByteArray()
        link.output.apply {
            write("MSCR".toByteArray())
            write(1)
            write(mode)
            writeShort(name.size)
            write(name)
            flush()
        }
        when (link.input.read()) {
            0 -> {}
            1 -> throw IOException("The PC did not accept")
            2 -> throw IOException("The PC is busy with another request")
            3 -> throw IOException("The PC could not capture its screen")
            else -> throw IOException("The PC closed the connection")
        }
        socket.soTimeout = 10_000
        return link
    }

    fun readFrame(link: Link, buffer: ByteArray?): Pair<ByteArray, Int> {
        val length = link.input.readInt()
        if (length <= 0 || length > MAX_FRAME) throw IOException("Bad data from the PC")
        val frame = if (buffer != null && buffer.size >= length) buffer else ByteArray(length + length / 2)
        link.input.readFully(frame, 0, length)
        return frame to length
    }

    fun acknowledge(link: Link) {
        link.output.write(1)
        link.output.flush()
    }

    /** Holds only the newest frame, so a slow link skips frames instead of lagging. */
    class Slot {
        private val lock = ReentrantLock()
        private val changed = lock.newCondition()
        private var frame: ByteArray? = null
        private var number = 0L
        private var closed = false

        fun put(newFrame: ByteArray) = lock.withLock {
            frame = newFrame
            number++
            changed.signalAll()
        }

        fun close() = lock.withLock {
            closed = true
            changed.signalAll()
        }

        /** The next new frame, or the last one again after a second; null once closed. */
        fun next(seen: Long): Pair<ByteArray, Long>? = lock.withLock {
            while (!closed) {
                val timedOut = number == seen && changed.awaitNanos(1_000_000_000) <= 0
                val current = frame
                if (!closed && current != null && (number != seen || timedOut)) return current to number
            }
            null
        }
    }

    /** Sends frames until the slot is closed or the link fails. */
    fun sendFrames(link: Link, slot: Slot) {
        var seen = 0L
        var unanswered = 0
        while (true) {
            while (unanswered >= WINDOW) {
                link.input.readByte()
                unanswered--
            }
            val (frame, number) = slot.next(seen) ?: return
            seen = number
            link.output.writeInt(frame.size)
            link.output.write(frame)
            link.output.flush()
            unanswered++
        }
    }

    /** Asks the local network for a PC. Returns its address and name. */
    fun discover(): Pair<String, String>? {
        DatagramSocket().use { socket ->
            socket.broadcast = true
            socket.soTimeout = 1_500
            val question = "MSCR?".toByteArray()
            val buffer = ByteArray(128)
            return try {
                socket.send(
                    DatagramPacket(question, question.size, InetAddress.getByName("255.255.255.255"), PORT),
                )
                val reply = DatagramPacket(buffer, buffer.size)
                socket.receive(reply)
                val text = String(buffer, 0, reply.length)
                if (text.startsWith("MSCR!")) reply.address.hostAddress!! to text.drop(5) else null
            } catch (_: IOException) {
                null
            }
        }
    }
}
