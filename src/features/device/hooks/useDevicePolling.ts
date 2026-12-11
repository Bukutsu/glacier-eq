import { i18n } from "@/lib/i18n";
import { useEffect, useState } from "react";
import { invoke } from "@/lib/rpc";

import { isDevDummyDevice } from "@/features/device/lib/devDevice";
import { isTauri } from "@/lib/platform";

import type { DeviceInfo } from "@/types";

import { chooseReconnectDevice } from "@/features/device/lib/reconnectDevice";
import { markDeviceLost } from "@/features/device/lib/deviceOperations";
import type { DeviceState } from "./useDeviceState";
import { retargetEditorToDevice } from "@/features/device/operations/retargetEditor";
import type { EqEditor } from "@/features/eq/hooks/useEqEditor";

import type { DeviceSessionOptions } from "./deviceSessionTypes";

export function useDevicePolling(
  device: DeviceState,
  editor: EqEditor,
  loadFirmwareVersion: (path: string, generation: number) => Promise<void>,
  options: DeviceSessionOptions,
) {
  const {
    reconnectEffectGenerationRef,
    manualDisconnectRef,
    expectedRestartUntilRef,
    ambiguousReconnectRef,
    pullEqRef,
    lastConnectedNameRef,
    setDevices,
    devPreviewDeviceRef,
    selectedDevice,
    setSelectedDevice,
    selectedDeviceRef,
    connected,
    connectedRef,
    connectedPathRef,
    connectedSessionIdRef,
    connectingPathRef,
    connectionGenerationRef,
    dispatchConnection,
    linkDown,
    setIsReconnecting,
    connectedDeviceName,
    setConnectedDeviceName,
    setFirmwareVersion,
    isBusy,
    setLastPushedPeq,
  } = device;
  const {
    noteEditorMutation,
    pushToUndoStack,
  } = editor;
  const { isAndroid, settings, reportStatus, reportLoss, setShowDeviceModal } =
    options;
  const [attachedDevice, setAttachedDevice] = useState<{ path: string } | null>(
    null,
  );

  useEffect(() => {
    if (connected) setAttachedDevice(null);
  }, [connected]);

  useEffect(() => {
    if (!isTauri() || !isAndroid) return;
    let active = true;
    let unregister: (() => void) | undefined;
    import("@tauri-apps/api/core")
      .then(({ addPluginListener }) =>
        addPluginListener<unknown>("hid", "device-attached", (payload) => {
          if (!active || connectedRef.current || connectingPathRef.current)
            return;
          if (
            typeof payload !== "object" ||
            payload === null ||
            !("path" in payload) ||
            typeof payload.path !== "string" ||
            !payload.path
          )
            return;
          // A new approved attachment is a new user action, unlike a routine
          // poll. It may resume connection after an explicit disconnect.
          dispatchConnection({ type: "manualDisconnect", value: false });
          dispatchConnection({ type: "ambiguous", value: false });
          setAttachedDevice({ path: payload.path });
        }),
      )
      .then((listener) => {
        const stop = () => {
          void listener.unregister().catch(() => {});
        };
        if (active) unregister = stop;
        else stop();
      })
      .catch((error) =>
        console.error("Failed to listen for Android USB attachments:", error),
      );
    return () => {
      active = false;
      unregister?.();
    };
  }, [isAndroid]);

  useEffect(() => {
    if (
      !isTauri() ||
      isAndroid ||
      !connected ||
      !selectedDevice ||
      isDevDummyDevice(selectedDevice) ||
      isBusy
    )
      return;

    let active = true;
    let timerId: ReturnType<typeof setTimeout> | null = null;
    const schedulePoll = () => {
      if (!active) return;
      timerId = setTimeout(runPoll, 1500);
    };
    const runPoll = async () => {
      try {
        const scannedDevices = await invoke<DeviceInfo[]>("list_devices");
        if (!active) return;
        if (scannedDevices.some((device) => device.path === selectedDevice)) {
          schedulePoll();
          return;
        }
        try {
          await invoke("disconnect_device", {
            expectedPath: selectedDevice,
            expectedSessionId: connectedSessionIdRef.current,
          });
        } catch (error) {
          if (!active) return;
          console.error("Failed to close disconnected device:", error);
        }
        if (!active) return;
        const expected = Date.now() < expectedRestartUntilRef.current;
        // This poll only runs while the DAC is idle, so a missing device is a
        // plain unplug. The sidebar and header show it reconnecting; an error
        // toast would make a routine replug look like a fault.
        markDeviceLost(
          {
            linkDown,
            setIsReconnecting,
            setLastPushedPeq,
            setFirmwareVersion,
            reportStatus: (report) => reportLoss({
              ...report,
              connection: expected
                ? undefined
                : { state: "disconnected", name: lastConnectedNameRef.current },
            }),
          },
          expected
            ? i18n.t(
                "device:useDevicePolling.dacIsRestartingWaitingToReconnect",
              )
            : i18n.t("device:useDevicePolling.lostConnectionToDevice"),
          "Device",
          "Info",
        );
      } catch {
        schedulePoll();
      }
    };

    schedulePoll();
    return () => {
      active = false;
      if (timerId) clearTimeout(timerId);
    };
  }, [connected, isAndroid, selectedDevice, isBusy, reportStatus]);

  useEffect(() => {
    const generation = ++reconnectEffectGenerationRef.current;
    if (
      connected ||
      manualDisconnectRef.current ||
      ambiguousReconnectRef.current ||
      (!attachedDevice && isDevDummyDevice(selectedDevice)) ||
      isBusy
    )
      return;

    let active = true;
    let timerId: ReturnType<typeof setTimeout> | null = null;
    const isCurrent = () =>
      active && reconnectEffectGenerationRef.current === generation;

    const schedulePoll = (delayMs: number) => {
      if (!isCurrent()) return;
      if (timerId) clearTimeout(timerId);
      if (document.visibilityState === "hidden") return;
      timerId = setTimeout(runPoll, delayMs);
    };

    // Guards against overlap: visibilitychange fires runPoll directly while
    // a scheduled poll may still be in flight.
    let polling = false;
    const runPoll = async () => {
      if (
        !isCurrent() ||
        ambiguousReconnectRef.current ||
        polling ||
        document.visibilityState === "hidden"
      )
        return;
      polling = true;
      try {
        const realDevices = await invoke<DeviceInfo[]>("list_devices");
        if (!isCurrent()) return;
        const deviceList = import.meta.env.DEV
          ? [...realDevices, devPreviewDeviceRef.current]
          : realDevices;
        setDevices(deviceList);

        const targetName = attachedDevice
          ? ""
          : connectedDeviceName || lastConnectedNameRef.current;
        const targetPath = attachedDevice?.path ?? selectedDevice;
        const exactPathMatch = targetPath
          ? realDevices.find((device) => device.path === targetPath)
          : undefined;
        const nameMatches = targetName
          ? realDevices.filter(
              (device) =>
                device.profile_name === targetName ||
                device.product_string === targetName,
            )
          : [];
        // An approved attach intent targets that USB device, never an unrelated
        // DAC that happens to remain on a hub.
        const found = attachedDevice
          ? exactPathMatch
          : chooseReconnectDevice(realDevices, targetPath, targetName);
        if (!exactPathMatch && nameMatches.length > 1) {
          dispatchConnection({ type: "ambiguous", value: true });
          setIsReconnecting(false);
          setShowDeviceModal(true);
          reportStatus({
            level: "Warn",
            message: i18n.t("device:useDevicePolling.multipleMatches"),
            toastType: "info",
            source: "Device",
            statusText: i18n.t(
              "device:useDevicePolling.chooseAMatchingDacToReconnect",
            ),
          });
          return;
        }

        if (found && isCurrent()) {
          const devName = found.profile_name || found.product_string || "DAC";
          reportStatus({
            level: "Info",
            message: i18n.t("device:useDevicePolling.reconnectingDevice", {
              devName: devName,
            }),
            toastType: null,
            source: "Device",
            statusText: i18n.t("device:useDevicePolling.reconnectingStatus"),
          });
          let openedSessionId: number | null = null;
          dispatchConnection({ type: "connectBegin", path: found.path });
          try {
            openedSessionId = await invoke<number | null>("connect_device", {
              path: found.path,
            });
            if (!isCurrent()) {
              await invoke("disconnect_device", {
                expectedPath: found.path,
                expectedSessionId: openedSessionId,
              }).catch(() => {});
              return;
            }
            selectedDeviceRef.current = found.path;
            setSelectedDevice(found.path);
            dispatchConnection({
              type: "linkUp",
              path: found.path,
              sessionId: openedSessionId,
            });
            dispatchConnection({ type: "connectEnd", path: found.path });
            setConnectedDeviceName(devName);
            lastConnectedNameRef.current = devName;
            setLastPushedPeq(null);
            const connectionGeneration = connectionGenerationRef.current;
            if (settings.auto_pull_on_connect && found.hardware_eq) {
              const pulled = await pullEqRef.current(
                true,
                found.path,
                found,
                true,
              );
              if (!pulled && !connectedRef.current) {
                if (openedSessionId !== null) {
                  await invoke("disconnect_device", {
                    expectedPath: found.path,
                    expectedSessionId: openedSessionId,
                  }).catch(() => {});
                }
                return;
              }
              // The read error is already reported; "Connected" after it
              // would read as success.
              if (!pulled) {
                setIsReconnecting(false);
                return;
              }
            } else {
              retargetEditorToDevice(editor, reportStatus, found);
            }
            await loadFirmwareVersion(found.path, connectionGeneration);
            if (
              connectionGenerationRef.current !== connectionGeneration ||
              connectedPathRef.current !== found.path
            )
              return;
            setIsReconnecting(false);
            reportStatus({
              level: "Info",
              message: i18n.t("device:useDevicePolling.connectedTo", {
                devName: devName,
              }),
              source: "Device",
              statusText: i18n.t("device:useDevicePolling.ready"),
              connection: Date.now() < expectedRestartUntilRef.current
                ? undefined
                : { state: "connected", name: devName },
            });
            return;
          } catch (err) {
            if (openedSessionId !== null) {
              try {
                await invoke("disconnect_device", {
                  expectedPath: found.path,
                  expectedSessionId: openedSessionId,
                }).catch(() => {});
              } catch {}
            }
            dispatchConnection({ type: "connectEnd", path: found.path });
            if (!isCurrent()) return;
            reportStatus({
              level: "Warn",
              message: i18n.t(
                "device:useDevicePolling.reconnectAttemptFailedRetrying",
                {
                  err: err,
                },
              ),
              toastType: null,
              source: "Device",
              statusText: i18n.t("device:useDevicePolling.reconnecting"),
            });
          }
        }
      } catch (error) {
        if (isCurrent()) console.error("Auto-reconnect poll error:", error);
      } finally {
        polling = false;
      }

      schedulePoll(800);
    };

    const handleVisibility = () => {
      if (document.visibilityState === "visible" && isCurrent()) {
        runPoll();
      }
    };

    document.addEventListener("visibilitychange", handleVisibility);
    schedulePoll(600);

    return () => {
      active = false;
      if (timerId) clearTimeout(timerId);
      document.removeEventListener("visibilitychange", handleVisibility);
    };
  }, [
    attachedDevice,
    connected,
    connectedDeviceName,
    selectedDevice,
    isBusy,
    loadFirmwareVersion,
    pushToUndoStack,
    noteEditorMutation,
    reportStatus,
    linkDown,
    settings.auto_pull_on_connect,
  ]);
}
