
// WebHID transport shared by the GPUI wasm app. Mirrors the browser app's
// navigator.hid handling: authorized devices are cached, and requestDevice
// must run inside a user gesture. Each device gets a promise transport
// (write/read/sleep/open) that the Rust session drives.
(() => {
  const hid = () => navigator.hid;
  const devices = [];
  // Keyed by device, not list index: a replugged DAC is a new HIDDevice.
  const transports = new WeakMap();

  const refresh = async () => {
    if (!hid()) return;
    try {
      const list = await hid().getDevices();
      devices.length = 0;
      devices.push(...list);
    } catch (error) {
      console.error("WebHID device list failed", error);
    }
  };

  function createTransport(device) {
    let opening = null;
    let queue = [];
    let resolvers = [];
    let listenerAttached = false;

    const onInputReport = (event) => {
      const bytes = new Uint8Array(
        event.data.buffer,
        event.data.byteOffset,
        event.data.byteLength,
      );
      const framed = new Uint8Array(bytes.length + 1);
      framed[0] = event.reportId;
      framed.set(bytes, 1);
      if (resolvers.length > 0) {
        resolvers.shift()(framed);
      } else {
        if (queue.length >= 50) queue.shift();
        queue.push(framed);
      }
    };

    const ensureOpen = async () => {
      if (device.opened && listenerAttached) return;
      opening ??= (async () => {
        if (!device.opened) await device.open();
        if (!listenerAttached) {
          device.addEventListener("inputreport", onInputReport);
          listenerAttached = true;
        }
      })();
      try {
        await opening;
      } finally {
        opening = null;
      }
    };

    return {
      open: ensureOpen,
      write: async (bytes) => {
        await ensureOpen();
        await device.sendReport(bytes[0], bytes.slice(1));
      },
      read: async (timeoutMs) => {
        await ensureOpen();
        if (queue.length > 0) return queue.shift();
        return new Promise((resolve) => {
          const resolver = (report) => {
            clearTimeout(timer);
            resolve(report);
          };
          const timer = setTimeout(() => {
            resolvers = resolvers.filter((r) => r !== resolver);
            // Empty means timeout in the session's DeviceIo contract.
            resolve(new Uint8Array(0));
          }, timeoutMs);
          resolvers.push(resolver);
        });
      },
      sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
    };
  }

  function transportFor(index) {
    const device = devices[index];
    if (!device) throw new Error("WebHID device is no longer authorized");
    if (!transports.has(device)) transports.set(device, createTransport(device));
    return transports.get(device);
  }

  window.glacierHid = {
    deviceCount: () => devices.length,
    productName: (index) => devices[index]?.productName ?? "",
    vendorId: (index) => devices[index]?.vendorId ?? 0,
    productId: (index) => devices[index]?.productId ?? 0,
    transport: transportFor,
    fetchText: async (url) => {
      const response = await fetch(url);
      if (!response.ok) throw new Error("Failed to fetch " + url + ": HTTP " + response.status);
      return await response.text();
    },
    request: async (filters) => {
      if (!hid()) throw new Error("WebHID is not available in this browser");
      // Called synchronously from the click handler, before the first await.
      const granted = await hid().requestDevice({ filters });
      await refresh();
      return granted.length;
    },
  };

  refresh();
  hid()?.addEventListener("connect", refresh);
  hid()?.addEventListener("disconnect", refresh);
})();
