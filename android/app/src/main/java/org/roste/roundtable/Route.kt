package org.roste.roundtable

import android.content.Context
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import androidx.annotation.DrawableRes
import androidx.annotation.RequiresApi

/** Where a call is heard and spoken into. The first there is is taken when a call starts. */
enum class Route(val label: String, @param:DrawableRes val icon: Int, private vararg val types: Int) {
    Bluetooth("Bluetooth", R.drawable.ic_bluetooth, AudioDeviceInfo.TYPE_BLUETOOTH_SCO, 26 /* TYPE_BLE_HEADSET */),
    Headset(
        "Headset",
        R.drawable.ic_headphones,
        AudioDeviceInfo.TYPE_WIRED_HEADSET,
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
        AudioDeviceInfo.TYPE_USB_HEADSET,
    ),
    Loud("Speaker", R.drawable.ic_volume_2, AudioDeviceInfo.TYPE_BUILTIN_SPEAKER),
    Earpiece("Earpiece", R.drawable.ic_ear, AudioDeviceInfo.TYPE_BUILTIN_EARPIECE),
    ;

    companion object {
        fun of(type: Int) = entries.find { type in it.types }
    }
}

/** Picks where a call is heard, and follows what is plugged in and taken away. */
class Router(context: Context, private val changed: (Route?, List<Route>) -> Unit) {
    private val audio = context.getSystemService(AudioManager::class.java)
    private var now: Route? = null
    private var had = emptyList<Route>()

    private val follow = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>) = look()

        override fun onAudioDevicesRemoved(removed: Array<out AudioDeviceInfo>) = look()
    }

    fun start() {
        audio.mode = AudioManager.MODE_IN_COMMUNICATION
        look()
        audio.registerAudioDeviceCallback(follow, null)
    }

    fun stop() {
        audio.unregisterAudioDeviceCallback(follow)
        if (Build.VERSION.SDK_INT >= 31) audio.clearCommunicationDevice() else old(null)
        audio.mode = AudioManager.MODE_NORMAL
    }

    fun take(route: Route) {
        if (Build.VERSION.SDK_INT >= 31) {
            val device = audio.availableCommunicationDevices.find { Route.of(it.type) == route } ?: return
            if (!audio.setCommunicationDevice(device)) return
        } else {
            old(route)
        }
        now = route
        changed(now, had)
    }

    /** A headset that is new is taken; one that went leaves the call to the next best. */
    private fun look() {
        val types = if (Build.VERSION.SDK_INT >= 31) types() else audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).map { it.type }
        val there = types.mapNotNull(Route::of).distinct().sorted()
        val new = there.firstOrNull { it !in had && it <= Route.Headset }
        had = there
        val best = new ?: there.firstOrNull().takeIf { now !in there }
        if (best != null) take(best) else changed(now, had)
    }

    @RequiresApi(31)
    private fun types() = audio.availableCommunicationDevices.map { it.type }

    /** Android 11, where a wired headset is taken by itself. */
    @Suppress("DEPRECATION")
    private fun old(route: Route?) {
        audio.isSpeakerphoneOn = route == Route.Loud
        if (route == Route.Bluetooth) audio.startBluetoothSco() else audio.stopBluetoothSco()
        audio.isBluetoothScoOn = route == Route.Bluetooth
    }
}
