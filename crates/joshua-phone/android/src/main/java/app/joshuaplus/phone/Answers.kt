package app.joshuaplus.phone

import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import java.util.concurrent.Executor

/**
 * An error Rust knows by its code (see `known_code` in `native.rs`). The text
 * is for the log and never holds a path or a name.
 */
internal class PhoneError(val code: String, text: String) : Exception(text)

/** Answers a command with what [work] returns, or with its error. */
internal fun Invoke.finish(work: () -> Any?) {
    val answer = try {
        work()
    } catch (e: PhoneError) {
        return reject(e.message, e.code)
    } catch (e: Exception) {
        val at = e.stackTrace.find { it.className.startsWith("app.joshuaplus") }
        return reject("${e.javaClass.simpleName} in ${at?.fileName}:${at?.lineNumber}", "io")
    }
    if (answer == null || answer == Unit) resolve() else resolveObject(answer)
}

/** The same, away from the main thread, which must never wait. */
internal fun Invoke.finishOn(executor: Executor, work: () -> Any?) = executor.execute { finish(work) }

/** A command can only answer with an object. */
internal fun value(answer: Any) = mapOf("value" to answer)

/** What Android tells Rust without being asked. `native.rs` reads these messages. */
internal class Events {
    @Volatile
    var channel: Channel? = null

    fun play() = command("play")

    fun pause() = command("pause")

    fun toggle() = command("toggle")

    fun next() = command("next")

    fun previous() = command("previous")

    fun seek(seconds: Double) = send(mapOf("command" to "seek", "seconds" to seconds))

    /** Somebody can see the app, or not any more. */
    fun visible(visible: Boolean) = send(mapOf("visible" to visible))

    /** Another app handed over these songs. */
    fun opened(addresses: List<String>) = send(mapOf("opened" to addresses))

    /** The film ended without anybody asking. */
    fun cameraStopped() = send(mapOf("camera" to "stopped"))

    /** An input was connected or is gone. */
    fun inputsChanged() = send(mapOf("inputs" to "changed"))

    /** A line for the log. */
    fun note(text: String) = send(mapOf("note" to text))

    private fun command(name: String) = send(mapOf("command" to name))

    private fun send(message: Map<String, Any>) {
        channel?.sendObject(message)
    }
}
