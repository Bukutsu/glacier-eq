import { i18n } from "@/lib/i18n";
import { localizeDeviceProgress } from "../lib/deviceProgress";
import { useEffect } from "react";
import { invoke, listen } from "@/lib/rpc";

import { isDevDummyDevice } from "@/features/device/lib/devDevice";

import { isTauri } from "@/lib/platform";

import {
  isHandledDeviceDisconnected,
  parseDeviceConnectingPayload,
  parseDeviceDisconnectedPayload,
} from "@/lib/asyncContext";
import type { OperationProgress } from "@/types";

import { markDeviceLost } from "@/features/device/lib/deviceOperations";
import type { DeviceState } from "./useDeviceState";

import type { DeviceSessionOptions } from "./deviceSessionTypes";

export function useDeviceEvents(
  device: DeviceState,
  options: DeviceSessionOptions,
) {
  const {
    reconnectEffectGenerationRef,
    manualDisconnectRef,
    expectedRestartUntilRef,
    connectedRef,
    connectedPathRef,
    connectedSessionIdRef,
    connectingPathRef,
    connectingSessionIdRef,
    connectionGenerationRef,
    dispatchConnection,
    handledDisconnectGenerationRef,
    linkDown,
    setIsReconnecting,
    setFirmwareVersion,
    setIsBusy,
    setProgress,
    connectOperationIdRef,
    setLastPushedPeq,
    eqOperationInFlightRef,
  } = device;
  const { isAndroid, reportStatus, reportLoss } = options;
  useEffect(() => {
    let active = true;
    const unlistenFns: (() => void)[] = [];

    const addListener = <T>(
      event: string,
      callback: (event: { payload: T }) => void,
    ) => {
      listen<T>(event, callback)
        .then((fn) => {
          if (active) unlistenFns.push(fn);
          else
            try {
              fn();
            } catch {}
        })
        .catch((error) => {
          if (active) console.error(`Failed to listen for ${event}:`, error);
        });
    };

    addListener<OperationProgress>("operation-progress", (event) => {
      if (event.payload.message.includes("(restart expected)")) {
        expectedRestartUntilRef.current = Date.now() + 15_000;
      }
      setProgress({
        ...event.payload,
        message: localizeDeviceProgress(event.payload.message),
      });
    });

    const handleDeviceConnecting = (event: { payload: unknown }) => {
      const payload = parseDeviceConnectingPayload(
        event.payload,
        connectingPathRef.current,
      );
      if (payload && connectingPathRef.current === payload.path) {
        dispatchConnection({
          type: "connectSession",
          path: payload.path,
          sessionId: payload.sessionId,
        });
      }
    };

    const handleDeviceDisconnected = (event: { payload: unknown }) => {
      const activePath = connectedPathRef.current;
      const payload = parseDeviceDisconnectedPayload(event.payload, activePath);
      const connectionGeneration = connectionGenerationRef.current;
      const pendingSessionId = connectingSessionIdRef.current;
      const isPendingConnection =
        !connectedRef.current &&
        payload !== null &&
        connectingPathRef.current === payload.path &&
        (pendingSessionId === null || payload.sessionId === pendingSessionId);
      if (
        payload?.reason &&
        (isPendingConnection ||
          (activePath === payload.path &&
            connectedSessionIdRef.current === payload.sessionId &&
            handledDisconnectGenerationRef.current !== connectionGeneration))
      ) {
        reportStatus({
          level: "Info",
          source: "HID",
          message: `session=${payload.sessionId} ${payload.reason}`,
          toastType: null,
        });
      }
      if (isPendingConnection) {
        // Android can fail its reader before connect_device resolves. Fence
        // that pending attempt instead of dropping the event merely because
        // the connected flag has not flipped yet.
        dispatchConnection({ type: "connectAbort" });
        connectOperationIdRef.current += 1;
        reconnectEffectGenerationRef.current += 1;
        handledDisconnectGenerationRef.current = connectionGeneration;
        invoke("disconnect_device", {
          expectedPath: payload.path,
          expectedSessionId: payload.sessionId,
        }).catch(() => {});
        markDeviceLost(
          {
            linkDown,
            setIsReconnecting,
            setLastPushedPeq,
            setFirmwareVersion,
            reportStatus: reportLoss,
          },
          i18n.t(
            "device:useDeviceEvents.lostConnectionWhileConnectingToDevice",
            {
              name: payload.name,
            },
          ),
        );
        setIsBusy(false);
        return;
      }
      if (
        isHandledDeviceDisconnected({
          payload,
          activePath,
          connected: connectedRef.current,
          manualDisconnect: manualDisconnectRef.current,
          devDummy: isDevDummyDevice(activePath ?? ""),
          alreadyHandled:
            handledDisconnectGenerationRef.current === connectionGeneration,
          activeSessionId: connectedSessionIdRef.current,
        })
      ) {
        return;
      }
      if (!payload) return;
      handledDisconnectGenerationRef.current = connectionGeneration;
      invoke("disconnect_device", {
        expectedPath: payload.path,
        expectedSessionId: payload.sessionId,
      }).catch(() => {});
      const expected = Date.now() < expectedRestartUntilRef.current;
      // Unplugging an idle DAC is routine and recovers by itself. Keep the
      // error toast for a loss that interrupts an EQ read or write.
      const routine = expected || !eqOperationInFlightRef.current;
      markDeviceLost(
        {
          linkDown,
          setIsReconnecting,
          setLastPushedPeq,
          setFirmwareVersion,
          reportStatus: reportLoss,
        },
        expected
          ? i18n.t("device:useDeviceEvents.dacIsRestartingWaitingToReconnect")
          : i18n.t("device:useDeviceEvents.lostConnectionToDeviceUnplugged", {
              name: payload.name,
            }),
        "Device",
        routine ? "Info" : "Error",
      );
    };

    addListener<unknown>("device-connecting", handleDeviceConnecting);
    addListener<unknown>("device-disconnected", handleDeviceDisconnected);

    if (isTauri() && isAndroid) {
      import("@tauri-apps/api/core")
        .then(({ addPluginListener }) =>
          addPluginListener<unknown>("hid", "device-disconnected", (payload) =>
            handleDeviceDisconnected({ payload }),
          ),
        )
        .then((listener) => {
          const unlisten = () => {
            listener.unregister().catch(() => {});
          };
          if (active) unlistenFns.push(unlisten);
          else unlisten();
        })
        .catch((error) =>
          console.error("Failed to listen for Android HID disconnects:", error),
        );
    }

    return () => {
      active = false;
      unlistenFns.forEach((fn) => {
        try {
          fn();
        } catch {}
      });
    };
  }, [isAndroid, reportStatus, linkDown]);
}
