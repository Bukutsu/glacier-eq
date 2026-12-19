package com.bukutsu.glaciereq.dev

import android.app.PendingIntent
import android.content.Intent
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbManager
import android.os.Looper
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.util.concurrent.PausedExecutorService
import org.junit.Assert.*
import org.junit.After
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.ShadowUsbManager
import org.robolectric.util.ReflectionHelpers

@Implements(UsbManager::class)
class PermissionUsbManager : ShadowUsbManager() {
    @Volatile var request: PendingIntent? = null

    @Implementation
    fun requestPermission(device: UsbDevice, callback: PendingIntent) {
        request = callback
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], shadows = [PermissionUsbManager::class])
class UsbModelTest {
    private val store = ViewModelStore()
    private val worker = PausedExecutorService()

    @After fun cleanup() {
        store.clear()
        worker.runAll()
    }

    private fun drain() {
        do {
            shadowOf(Looper.getMainLooper()).idle()
        } while (worker.runAll() > 0)
    }

    @Test fun denyRetryAndIgnoreStaleGrantAfterDetach() {
        val app = RuntimeEnvironment.getApplication()
        val factory = viewModelFactory { initializer { UsbModel(app, worker) } }
        val model = ViewModelProvider.create(store, factory)[UsbModel::class]
        val manager = Shadow.extract<PermissionUsbManager>(app.getSystemService(UsbManager::class.java))
        val usb = Shadow.newInstanceOf(UsbDevice::class.java)
        ReflectionHelpers.setField(usb, "mName", "/dev/bus/usb/001/002")
        ReflectionHelpers.setField(usb, "mVendorId", 0x3302)
        ReflectionHelpers.setField(usb, "mProductId", 0x43E8)
        fun attach() {
            manager.addOrUpdateUsbDevice(usb, false)
            app.sendBroadcast(Intent(UsbManager.ACTION_USB_DEVICE_ATTACHED).putExtra(UsbManager.EXTRA_DEVICE, usb))
            drain()
            assertEquals("TRN Black Pearl", model.devices.single().name)
        }
        fun request(): PendingIntent {
            manager.request = null
            model.connect(model.devices.single())
            drain()
            return checkNotNull(manager.request) { "Permission not requested: ${model.notice}" }
        }

        attach()
        request().send()
        drain()
        assertNull(model.current)
        assertTrue(model.notice, model.notice.contains("permission denied"))
        val old = request()
        val previous = checkNotNull(model.current)
        manager.removeUsbDevice(usb)
        app.sendBroadcast(Intent(UsbManager.ACTION_USB_DEVICE_DETACHED).putExtra(UsbManager.EXTRA_DEVICE, usb))
        drain()
        assertNull(model.current)
        assertTrue(previous.cancelled)
        assertThrows(IllegalStateException::class.java) { previous.port().write(1, byteArrayOf()) }
        attach()
        val fresh = request()
        old.send()
        drain()
        assertNotNull(model.current?.permissionToken)
        manager.addOrUpdateUsbDevice(usb, true)
        fresh.send()
        drain()
        // The synthetic device has no HID interfaces. A grant must reach open and fail cleanly.
        assertNull(model.current)
        assertTrue(model.notice, model.notice.isNotEmpty() && !model.notice.contains("permission denied"))
    }
}
