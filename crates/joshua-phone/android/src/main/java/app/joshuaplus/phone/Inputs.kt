package app.joshuaplus.phone

import android.content.Context
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Handler

private val USB = setOf(
    AudioDeviceInfo.TYPE_USB_DEVICE, AudioDeviceInfo.TYPE_USB_HEADSET, AudioDeviceInfo.TYPE_USB_ACCESSORY
)
private val WIRED = setOf(
    AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_LINE_ANALOG, AudioDeviceInfo.TYPE_LINE_DIGITAL
)

/**
 * What the phone can record from. The microphone of Bluetooth headphones is
 * left out: it would turn them into a telephone.
 */
internal class Inputs(private val context: Context, private val audio: AudioManager) {
    fun connected(): List<AudioDeviceInfo> = audio.getDevices(AudioManager.GET_DEVICES_INPUTS)
        .filter { it.type in USB || it.type in WIRED || it.type == AudioDeviceInfo.TYPE_BUILTIN_MIC }
        .distinctBy(::idOf) // some phones list each of their microphones
        .sortedBy(::rank)

    /**
     * What the user chose, if it is connected. Otherwise an interface that also
     * plays the song comes first, then other USB devices, a headset, and the
     * phone's own microphone.
     */
    fun pick(chosen: String?): AudioDeviceInfo? {
        val inputs = connected()
        return inputs.find { idOf(it) == chosen } ?: inputs.firstOrNull()
    }

    private fun rank(input: AudioDeviceInfo): Int = when {
        input.type in USB && playsToo(input) -> 0
        input.type in USB -> 1
        input.type in WIRED -> 2
        else -> 3
    }

    private fun playsToo(input: AudioDeviceInfo) = audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
        .any { it.type in USB && it.productName.toString() == input.productName.toString() }

    /**
     * Stays the same when it is connected again. Android numbers its devices
     * anew every time, and one device can be a "headset" once and a "device"
     * the next time.
     */
    fun idOf(input: AudioDeviceInfo): String = when (input.type) {
        in USB -> "usb:${input.productName}"
        AudioDeviceInfo.TYPE_BUILTIN_MIC -> "phone"
        else -> "wired"
    }

    fun nameOf(input: AudioDeviceInfo): String = when (input.type) {
        in USB -> input.productName.toString().removePrefix("USB-Audio - ")
        AudioDeviceInfo.TYPE_BUILTIN_MIC -> context.getString(R.string.phone_microphone)
        else -> context.getString(R.string.wired_headset)
    }

    /** Calls [changed] on [queue] whenever an input is connected or goes. */
    fun watch(queue: Handler, changed: () -> Unit) {
        audio.registerAudioDeviceCallback(object : AudioDeviceCallback() {
            private var known: List<String>? = null

            override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>) = look()

            override fun onAudioDevicesRemoved(removed: Array<out AudioDeviceInfo>) = look()

            // It is called once at the start, and for outputs too.
            private fun look() {
                val now = connected().map(::idOf)
                if (known != null && known != now) changed()
                known = now
            }
        }, queue)
    }
}
