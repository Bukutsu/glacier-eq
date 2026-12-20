package com.bukutsu.glaciereq.dev.hid

import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbDeviceConnection
import android.hardware.usb.UsbEndpoint
import android.hardware.usb.UsbInterface
import android.hardware.usb.UsbRequest
import android.util.Log
import java.nio.ByteBuffer
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

private const val TAG = "GlacierEqHid"
private const val MAX_QUEUED_READS = 64
private const val READ_POLL_SLICE_MS = 100L

internal fun sameUsbDevice(left: UsbDevice, right: UsbDevice): Boolean =
    left.deviceName == right.deviceName
        && left.vendorId == right.vendorId
        && left.productId == right.productId
        && left.deviceId == right.deviceId

sealed class HidResult<out T> {
    data class Success<T>(val data: T) : HidResult<T>()
    data class Error(val message: String, val exception: Exception? = null) : HidResult<Nothing>() {
        init {
            Log.e(TAG, message, exception)
        }
    }
}

// Control and interrupt OUT both omit a zero ID. Black Pearl needs all 64 bytes.
internal fun outputReport(vid: Int, pid: Int, reportId: Int, payload: ByteArray): ByteArray {
    if (reportId == 0) return payload
    val framed = byteArrayOf(reportId.toByte()) + payload
    return if (vid == 0x3302 && pid == 0x43E8 && reportId == 0x4B && framed.size < 64) {
        framed.copyOf(64)
    } else framed
}

class HidDevice(
    private val usbDevice: UsbDevice,
    private val deviceConnection: UsbDeviceConnection,
    private val sessionId: Long,
    private val onDisconnected: (HidDevice) -> Unit
) {
    private var usbInEndpoint: UsbEndpoint? = null
    private var usbOutEndpoint: UsbEndpoint? = null
    private var usbInterface: UsbInterface? = null

    /** Diagnostics for callers' logs after initialize(). */
    val claimedInterfaceInfo: String
        get() {
            val intf = usbInterface ?: return "none"
            fun epInfo(ep: UsbEndpoint?) = ep?.let {
                "addr=0x${it.address.toString(16)} type=${it.type} max=${it.maxPacketSize}"
            } ?: "none"
            return "iface id=${intf.id} class=${intf.interfaceClass} sub=${intf.interfaceSubclass} proto=${intf.interfaceProtocol} in=[${epInfo(usbInEndpoint)}] out=[${epInfo(usbOutEndpoint)}]"
        }

    private val readQueue = LinkedBlockingQueue<ByteArray>(MAX_QUEUED_READS)
    private val operationLock = Any()
    private val connectionLock = Any()
    @Volatile
    private var isReading = false
    @Volatile
    private var closed = false
    @Volatile
    private var resourcesReleased = false
    private var readThread: Thread? = null
    @Volatile
    private var activeReadRequest: UsbRequest? = null

    val path: String
        get() = usbDevice.deviceName

    val connectionSessionId: Long
        get() = sessionId

    val displayName: String
        get() = usbDevice.productName ?: usbDevice.deviceName

    fun matchesDevice(device: UsbDevice): Boolean = sameUsbDevice(usbDevice, device)

    // Initialize and connect to the device
    fun initialize(): HidResult<Unit> {
        try {
            var selectedInterface: UsbInterface? = null
            var firstHidInterface: UsbInterface? = null
            for (i in 0 until usbDevice.interfaceCount) {
                val intf = usbDevice.getInterface(i)
                Log.i(TAG, "Interface Index: $i, ID: ${intf.id}, Class: ${intf.interfaceClass}, Subclass: ${intf.interfaceSubclass}, Protocol: ${intf.interfaceProtocol}, Endpoints: ${intf.endpointCount}")
                if (intf.interfaceClass == UsbConstants.USB_CLASS_HID) {
                    var hasIn = false
                    var hasOut = false
                    for (j in 0 until intf.endpointCount) {
                        val ep = intf.getEndpoint(j)
                        if (ep.type == UsbConstants.USB_ENDPOINT_XFER_INT) {
                            if (ep.direction == UsbConstants.USB_DIR_IN) {
                                hasIn = true
                            } else if (ep.direction == UsbConstants.USB_DIR_OUT) {
                                hasOut = true
                            }
                        }
                    }
                    Log.i(TAG, "Interface $i is HID: hasIn=$hasIn, hasOut=$hasOut")
                    if (firstHidInterface == null) {
                        firstHidInterface = intf
                    }
                    if (hasIn && hasOut && selectedInterface == null) {
                        selectedInterface = intf
                    }
                }
            }
            if (selectedInterface == null) {
                selectedInterface = firstHidInterface
            }
            if (selectedInterface == null) {
                for (i in 0 until usbDevice.interfaceCount) {
                    val intf = usbDevice.getInterface(i)
                    var hasIn = false
                    var hasOut = false
                    for (j in 0 until intf.endpointCount) {
                        val ep = intf.getEndpoint(j)
                        if (ep.type == UsbConstants.USB_ENDPOINT_XFER_INT) {
                            if (ep.direction == UsbConstants.USB_DIR_IN) {
                                hasIn = true
                            } else if (ep.direction == UsbConstants.USB_DIR_OUT) {
                                hasOut = true
                            }
                        }
                    }
                    if (hasIn && hasOut) {
                        selectedInterface = intf
                        break
                    }
                }
            }
            if (usbDevice.interfaceCount == 0) {
                return HidResult.Error("Device has no interfaces")
            }
            val usbInterface = selectedInterface ?: usbDevice.getInterface(0)
            this.usbInterface = usbInterface

            // Log device details
            Log.i(TAG, "Interface Count: ${usbDevice.interfaceCount}")
            Log.i(TAG, "Using Interface ID: ${usbInterface.id}")
            Log.i(TAG, "Interface Class: ${usbInterface.interfaceClass}")
            Log.i(TAG, "Interface Subclass: ${usbInterface.interfaceSubclass}")
            Log.i(TAG, "Interface Protocol: ${usbInterface.interfaceProtocol}")
            Log.i(TAG, "Interface Endpoint Count: ${usbInterface.endpointCount}")

            // Find IN and OUT endpoints
            for (i in 0 until usbInterface.endpointCount) {
                val endpoint: UsbEndpoint = usbInterface.getEndpoint(i)
                Log.i(TAG, "Endpoint ID: ${endpoint.endpointNumber}, Type: ${endpoint.type}, MaxPacketSize: ${endpoint.maxPacketSize}")
                Log.i(
                    TAG,
                    "Endpoint Direction: ${if (endpoint.direction == UsbConstants.USB_DIR_IN) "IN" else "OUT"}"
                )
                if (endpoint.direction == UsbConstants.USB_DIR_IN && endpoint.type == UsbConstants.USB_ENDPOINT_XFER_INT) {
                    Log.i(TAG, "Found IN endpoint: maxPacketSize=${endpoint.maxPacketSize}")
                    usbInEndpoint = endpoint
                }
                if (endpoint.direction == UsbConstants.USB_DIR_OUT && endpoint.type == UsbConstants.USB_ENDPOINT_XFER_INT) {
                    Log.i(TAG, "Found OUT endpoint: maxPacketSize=${endpoint.maxPacketSize}")
                    usbOutEndpoint = endpoint
                }
            }

            // Claim interface
            val claimed = deviceConnection.claimInterface(usbInterface, true)
            if (!claimed) {
                closeConnection()
                return HidResult.Error("Failed to claim interface")
            }
            Log.i(TAG, "Interface claimed successfully")

            return HidResult.Success(Unit)
        } catch (e: Exception) {
            closeConnection()
            return HidResult.Error("Error initializing device: ${e.message}", e)
        }
    }

    fun startReading(): HidResult<Unit> {
        val endpoint = usbInEndpoint ?: return HidResult.Error("Cannot start reader: IN endpoint not available")
        val request = UsbRequest()
        if (!request.initialize(deviceConnection, endpoint)) {
            Log.e(TAG, "Read thread: failed to initialize UsbRequest")
            request.close()
            return HidResult.Error("Failed to initialize USB read endpoint")
        }

        val thread = Thread {
            Log.i(TAG, "Background read thread started using UsbRequest")
            val bufferSize = maxOf(endpoint.maxPacketSize, 64)
            var readFailed = false
            try {
                var failureCount = 0
                val buffer = ByteBuffer.allocateDirect(bufferSize)
                while (isReading && !closed) {
                    buffer.clear()

                    val queued = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
                        request.queue(buffer)
                    } else {
                        @Suppress("DEPRECATION")
                        request.queue(buffer, bufferSize)
                    }

                    if (!queued) {
                        Log.e(TAG, "Read thread: failed to queue UsbRequest")
                        failureCount++
                        if (failureCount > 5) {
                            Log.w(TAG, "Read thread: persistent queue failure (device disconnected), stopping loop")
                            readFailed = true
                            break
                        }
                        Thread.sleep(100)
                        continue
                    }

                    // closeConnection may have cancelled the request just
                    // before this thread queued it. Recheck under the same lock
                    // and cancel the newly queued request before waiting.
                    val stopAfterQueue = synchronized(connectionLock) {
                        if (isReading && !closed) {
                            false
                        } else {
                            try {
                                request.cancel()
                            } catch (_: Exception) {}
                            true
                        }
                    }
                    if (stopAfterQueue) break

                    val completed = deviceConnection.requestWait()
                    if (!isReading || closed) break
                    if (completed == null) {
                        failureCount++
                        if (failureCount > 5) {
                            Log.w(TAG, "Read thread: repeated requestWait failure, stopping loop")
                            readFailed = true
                            break
                        }
                        Thread.sleep(10)
                        continue
                    }
                    if (completed !== request) {
                        Log.w(TAG, "Read thread: unexpected UsbRequest completion")
                        failureCount++
                        if (failureCount > 5) {
                            readFailed = true
                            break
                        }
                        continue
                    }
                    failureCount = 0

                    val bytesRead = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
                        val size = buffer.position()
                        buffer.flip()
                        size
                    } else {
                        buffer.flip()
                        buffer.remaining()
                    }

                    if (bytesRead > 0) {
                        val data = ByteArray(bytesRead)
                        buffer.get(data)
                        Log.i(TAG, "Read thread: got data (size=$bytesRead): " + data.joinToString(", ") { String.format("%02X", it) })
                        if (!readQueue.offer(data)) {
                            readQueue.poll()
                            readQueue.offer(data)
                        }
                    }
                }
            } catch (e: InterruptedException) {
                readFailed = !closed
                Log.i(TAG, "Read thread interrupted")
            } catch (e: Exception) {
                readFailed = !closed
                Log.e(TAG, "Read thread exception: ${e.message}", e)
            } finally {
                try {
                    request.cancel()
                    request.close()
                } catch (_: Exception) {}
                synchronized(connectionLock) {
                    if (activeReadRequest === request) activeReadRequest = null
                }
                if (readFailed && !closed) {
                    // Release the claimed interface before notifying the
                    // frontend. The callback may immediately start a reconnect;
                    // an event that races ahead of release would leave the old
                    // device interface claimed.
                    releaseConnectionResources()
                    onDisconnected(this)
                } else {
                    val releaseFromReader = synchronized(connectionLock) {
                        closed && readThread === Thread.currentThread()
                    }
                    if (releaseFromReader) {
                        // If closeConnection was requested from the reader itself,
                        // defer resource release until this thread has finished.
                        releaseConnectionResources()
                    }
                }
                Log.i(TAG, "Background read thread stopped")
            }
        }

        synchronized(connectionLock) {
            if (closed) {
                try {
                    request.cancel()
                    request.close()
                } catch (_: Exception) {}
                return HidResult.Error("Cannot start reader: device is closed")
            }
            isReading = true
            readQueue.clear()
            activeReadRequest = request
            readThread = thread
            thread.start()
        }
        return HidResult.Success(Unit)
    }

    // Read data from the device queue (thread-safe, timed block)
    fun read(timeout: Int): HidResult<ByteArray> = synchronized(operationLock) {
        if (usbInEndpoint == null) {
            return@synchronized HidResult.Error("Cannot read: IN endpoint not available")
        }

        val deadline = if (timeout < 0) {
            Long.MAX_VALUE
        } else {
            System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(timeout.toLong())
        }
        try {
            while (!closed) {
                val remainingNanos = deadline - System.nanoTime()
                if (timeout >= 0 && remainingNanos <= 0) break
                val waitMs = if (timeout < 0) {
                    READ_POLL_SLICE_MS
                } else {
                    minOf(
                        READ_POLL_SLICE_MS,
                        TimeUnit.NANOSECONDS.toMillis(remainingNanos).coerceAtLeast(1L)
                    )
                }
                val data = readQueue.poll(waitMs, TimeUnit.MILLISECONDS)
                if (data != null) {
                    Log.i(TAG, "read: got data from queue (size=${data.size}): " + data.joinToString(", ") { String.format("%02X", it) })
                    return@synchronized HidResult.Success(data)
                }
            }
            HidResult.Success(ByteArray(0))
        } catch (e: InterruptedException) {
            Thread.currentThread().interrupt()
            HidResult.Success(ByteArray(0))
        } catch (e: Exception) {
            HidResult.Error("Read error: ${e.message}", e)
        }
    }

    // Write an HID report. The report ID is kept separate because it belongs in
    // SET_REPORT's wValue, while interrupt transfers only include it when non-zero.
    fun write(reportId: Int, data: ByteArray): HidResult<Unit> {
        if (reportId !in 0..0xFF) {
            return HidResult.Error("Report ID is out of range: $reportId")
        }

        return synchronized(operationLock) {
            synchronized(connectionLock) {
                if (closed) {
                    HidResult.Error("Cannot write: device is closed")
                } else {
                    val payload = outputReport(usbDevice.vendorId, usbDevice.productId, reportId, data)
                    // Many USB HID DACs only process commands sent through SET_REPORT.
                    val controlResult = writeViaControlTransfer(reportId, payload)
                    if (controlResult is HidResult.Success) {
                        controlResult
                    } else {
                        val outEndpoint = usbOutEndpoint
                        if (outEndpoint == null) {
                            HidResult.Error("Failed to write: OUT endpoint is not available and SET_REPORT failed")
                        } else {
                            val interruptData = payload
                            if (interruptData.size > outEndpoint.maxPacketSize) {
                                HidResult.Error(
                                    "Interrupt OUT report is ${interruptData.size} bytes, " +
                                        "but the endpoint accepts ${outEndpoint.maxPacketSize}"
                                )
                            } else try {
                                val bytesWritten = deviceConnection.bulkTransfer(
                                    outEndpoint,
                                    interruptData,
                                    interruptData.size,
                                    1000
                                )
                                Log.i(TAG, "write (bulkTransfer): wrote $bytesWritten/${interruptData.size} bytes")
                                if (bytesWritten == interruptData.size) {
                                    HidResult.Success(Unit)
                                } else {
                                    HidResult.Error(
                                        "Failed to write via SET_REPORT or interrupt OUT endpoint. " +
                                            "Last result=$bytesWritten"
                                    )
                                }
                            } catch (e: Exception) {
                                HidResult.Error("Interrupt OUT transfer failed: ${e.message}", e)
                            }
                        }
                    }
                }
            }
        }
    }

    // SET_REPORT receives the report ID for numbered reports. Unnumbered HID
    // reports omit the zero ID byte from the control-transfer payload.
    private fun writeViaControlTransfer(reportId: Int, controlData: ByteArray): HidResult<Unit> {
        val ifaceId = usbInterface?.id
            ?: return HidResult.Error("Cannot write: interface is not available")
        val wValue = 0x0200 or reportId

        Log.i(TAG, "write (controlTransfer): SET_REPORT reportId=0x${String.format("%02X", reportId)}, ifaceId=$ifaceId, dataSize=${controlData.size}")

        return try {
            val result = deviceConnection.controlTransfer(
                0x21,       // bmRequestType: host-to-device, class, interface
                0x09,       // bRequest: SET_REPORT
                wValue,     // wValue: report type (output=0x02) | report ID
                ifaceId,    // wIndex: interface number
                controlData,
                controlData.size,
                1000
            )

            Log.i(TAG, "write (controlTransfer): result=$result")
            if (result == controlData.size) {
                HidResult.Success(Unit)
            } else {
                HidResult.Error("SET_REPORT failed: result=$result, expected=${controlData.size}")
            }
        } catch (e: Exception) {
            HidResult.Error("SET_REPORT failed: ${e.message}", e)
        }
    }

    // Close the connection and release resources. This method is idempotent.
    fun closeConnection() {
        val thread: Thread?
        synchronized(connectionLock) {
            if (closed) return
            closed = true
            isReading = false
            try {
                activeReadRequest?.let { request ->
                    request.cancel()
                }
            } catch (_: Exception) {}
            thread = readThread
        }

        if (thread != null && thread === Thread.currentThread()) {
            Log.e(TAG, "Connection close requested from the HID reader thread")
            return
        }

        if (thread != null && thread !== Thread.currentThread()) {
            thread.interrupt()
            try {
                thread.join(1000)
            } catch (_: InterruptedException) {
                Thread.currentThread().interrupt()
            }
            if (thread.isAlive) {
                // Do not report a successful close while the interface is
                // still claimed. Closing the connection/request is the bounded
                // escape hatch for a wedged driver; the idempotent release
                // guard makes the reader's eventual finally block harmless.
                Log.w(TAG, "Reader did not exit within 1s; forcing connection release")
                releaseConnectionResources()
                return
            }
        }

        releaseConnectionResources()
    }

    private fun releaseConnectionResources() {
        val shouldRelease = synchronized(connectionLock) {
            if (resourcesReleased) {
                false
            } else {
                resourcesReleased = true
                closed = true
                readThread = null
                readQueue.clear()
                true
            }
        }
        if (!shouldRelease) return
        try {
            usbInterface?.let {
                deviceConnection.releaseInterface(it)
            }
            deviceConnection.close()
        } catch (e: Exception) {
            Log.e(TAG, "Error closing connection: ${e.message}")
        }
    }
}
