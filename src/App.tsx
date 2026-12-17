import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Lang, strings } from "./i18n";

interface DiscoveredPeer {
  device_id: string;
  device_name: string;
  platform: "macos" | "windows";
  host: string;
  port: number;
  screen_width: number;
  screen_height: number;
}

interface ScreenNode {
  device_id: string;
  device_name: string;
  platform: "macos" | "windows";
  is_local: boolean;
  x: number;
  y: number;
  width: number;
  height: number;
}

interface AppSnapshot {
  device_id: string;
  device_name: string;
  platform: "macos" | "windows";
  port: number;
  sharing_enabled: boolean;
  swap_cmd_ctrl: boolean;
  pairing_pin: string;
  require_pin: boolean;
  last_connected_pin: string | null;
  permissions: {
    platform: "macos" | "windows";
    accessibility_granted: boolean;
    input_monitoring_granted: boolean;
  };
  capture_active: boolean;
  capture_error: string | null;
  control_owner: string;
  primary_display: {
    width: number;
    height: number;
  } | null;
  discovered_peers: DiscoveredPeer[];
  connected_peer_ids: string[];
  screens: ScreenNode[];
}

const FALLBACK_SNAPSHOT: AppSnapshot = {
  device_id: "preview",
  device_name: "Pliw Mac",
  platform: "macos",
  port: 24816,
  sharing_enabled: false,
  swap_cmd_ctrl: true,
  pairing_pin: "000000",
  require_pin: true,
  last_connected_pin: null,
  permissions: {
    platform: "macos",
    accessibility_granted: false,
    input_monitoring_granted: false,
  },
  capture_active: false,
  capture_error: null,
  control_owner: "local",
  primary_display: { width: 1728, height: 1117 },
  discovered_peers: [],
  connected_peer_ids: [],
  screens: [
    {
      device_id: "preview",
      device_name: "Pliw Mac",
      platform: "macos",
      is_local: true,
      x: 0,
      y: 0,
      width: 1728,
      height: 1117,
    },
  ],
};

function formatAspect(w: number, h: number): string {
  const gcd = (a: number, b: number): number => (b === 0 ? a : gcd(b, a % b));
  const rw = Math.round(w);
  const rh = Math.round(h);
  if (rw <= 0 || rh <= 0) return "";
  const d = gcd(rw, rh);
  const aw = rw / d;
  const ah = rh / d;
  if (aw <= 32 && ah <= 32) {
    return `${aw}:${ah}`;
  }
  return `${(rw / rh).toFixed(2)}:1`;
}

export function App() {
  const [lang, setLang] = useState<Lang>("th");
  const [snapshot, setSnapshot] = useState<AppSnapshot>(FALLBACK_SNAPSHOT);
  const [dragId, setDragId] = useState<string | null>(null);
  const [canvasW, setCanvasW] = useState<number>(660);
  const [customPinDraft, setCustomPinDraft] = useState<string>("");
  const [pinInputs, setPinInputs] = useState<Record<string, string>>({});
  const [statusError, setStatusError] = useState<string | null>(null);
  const canvasRef = useRef<HTMLDivElement | null>(null);
  const dragOriginRef = useRef<{
    pointerX: number;
    pointerY: number;
    nodeX: number;
    nodeY: number;
    scale: number;
    offsetX: number;
    offsetY: number;
  } | null>(null);

  const t = strings[lang];

  async function refresh() {
    try {
      const data = await invoke<AppSnapshot>("get_snapshot");
      setSnapshot(data);
      setCustomPinDraft((prev) => (prev === "" ? data.pairing_pin : prev));
    } catch {
      // Browser preview fallback when Tauri runtime is not attached
    }
  }

  useEffect(() => {
    refresh();
    const timer = window.setInterval(() => {
      if (!dragId) {
        refresh();
      }
    }, 2500);
    return () => window.clearInterval(timer);
  }, [dragId]);

  useEffect(() => {
    const el = canvasRef.current;
    if (!el) return;
    const updateWidth = () => {
      if (el.clientWidth > 0) setCanvasW(el.clientWidth);
    };
    updateWidth();
    const observer = new ResizeObserver(updateWidth);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  async function onToggleSharing() {
    const next = !snapshot.sharing_enabled;
    setStatusError(null);
    try {
      await invoke("toggle_sharing", { enabled: next });
      setSnapshot((prev) => ({ ...prev, sharing_enabled: next }));
    } catch (err) {
      setStatusError(String(err));
    }
  }

  async function onToggleSwap() {
    const next = !snapshot.swap_cmd_ctrl;
    setSnapshot((prev) => ({ ...prev, swap_cmd_ctrl: next }));
    try {
      await invoke("set_swap_cmd_ctrl", { swap: next });
    } catch {
      // Preview mode
    }
  }

  async function onRotatePin() {
    setStatusError(null);
    try {
      const pin = await invoke<string>("rotate_pin");
      setSnapshot((prev) => ({ ...prev, pairing_pin: pin }));
      setCustomPinDraft(pin);
    } catch (err) {
      setStatusError(String(err));
    }
  }

  async function onSaveCustomPin() {
    setStatusError(null);
    try {
      const pin = await invoke<string>("set_custom_pin", {
        pin: customPinDraft,
      });
      setSnapshot((prev) => ({ ...prev, pairing_pin: pin }));
      setCustomPinDraft(pin);
    } catch (err) {
      setStatusError(String(err));
    }
  }

  async function onToggleNoPinMode(noPin: boolean) {
    setStatusError(null);
    const requirePin = !noPin;
    setSnapshot((prev) => ({ ...prev, require_pin: requirePin }));
    try {
      await invoke("set_require_pin", { require: requirePin });
    } catch (err) {
      setStatusError(String(err));
    }
  }

  async function onConnectPeer(deviceId: string) {
    setStatusError(null);
    const pin = (pinInputs[deviceId] ?? "").trim();
    try {
      await invoke("connect_peer", { deviceId, pin });
      await refresh();
    } catch (err) {
      setStatusError(String(err));
    }
  }

  async function onDisconnectPeer(deviceId: string) {
    setStatusError(null);
    try {
      await invoke("disconnect_peer", { deviceId });
      await refresh();
    } catch (err) {
      setStatusError(String(err));
    }
  }

  async function onRequestPermissions() {
    setStatusError(null);
    try {
      await invoke("request_permissions");
      await refresh();
    } catch (err) {
      setStatusError(String(err));
    }
  }

  async function onTestHop(deviceId: string) {
    setStatusError(null);
    try {
      await invoke("test_hop", { deviceId });
      await refresh();
    } catch (err) {
      setStatusError(String(err));
    }
  }

  async function onQuickSnap(
    node: ScreenNode,
    side: "left" | "right" | "top" | "bottom"
  ) {
    const local = snapshot.screens.find((s) => s.is_local);
    if (!local) return;
    let targetX = local.x;
    let targetY = local.y;
    if (side === "right") {
      targetX = local.x + local.width;
      targetY = local.y + (local.height - node.height) * 0.5;
    } else if (side === "left") {
      targetX = local.x - node.width;
      targetY = local.y + (local.height - node.height) * 0.5;
    } else if (side === "top") {
      targetX = local.x + (local.width - node.width) * 0.5;
      targetY = local.y - node.height;
    } else {
      targetX = local.x + (local.width - node.width) * 0.5;
      targetY = local.y + local.height;
    }
    try {
      const [snappedX, snappedY] = await invoke<[number, number]>(
        "set_screen_position",
        {
          deviceId: node.device_id,
          x: Math.round(targetX),
          y: Math.round(targetY),
          width: node.width,
          height: node.height,
        }
      );
      setSnapshot((prev) => ({
        ...prev,
        screens: prev.screens.map((s) =>
          s.device_id === node.device_id
            ? { ...s, x: snappedX, y: snappedY }
            : s
        ),
      }));
    } catch (err) {
      setStatusError(String(err));
    }
  }

  const canvasH = 220;
  const pad = 28;
  const screens = snapshot.screens;
  const remoteScreens = screens.filter((s) => !s.is_local);

  // Compute viewport transform; lock it while dragging so the canvas never jumps under the pointer
  let scale: number;
  let offsetX: number;
  let offsetY: number;

  if (dragId && dragOriginRef.current) {
    scale = dragOriginRef.current.scale;
    offsetX = dragOriginRef.current.offsetX;
    offsetY = dragOriginRef.current.offsetY;
  } else {
    let minX = 0;
    let minY = 0;
    let maxX = 1440;
    let maxY = 900;
    if (screens.length > 0) {
      minX = Math.min(...screens.map((s) => s.x));
      minY = Math.min(...screens.map((s) => s.y));
      maxX = Math.max(...screens.map((s) => s.x + s.width));
      maxY = Math.max(...screens.map((s) => s.y + s.height));
    }
    const spanW = Math.max(maxX - minX, 1440);
    const spanH = Math.max(maxY - minY, 900);
    scale = Math.min(
      (canvasW - pad * 2) / spanW,
      (canvasH - pad * 2) / spanH,
      0.11
    );
    offsetX = (canvasW - (maxX - minX) * scale) * 0.5 - minX * scale;
    offsetY = (canvasH - (maxY - minY) * scale) * 0.5 - minY * scale;
  }

  function onPointerDown(
    node: ScreenNode,
    e: React.PointerEvent<HTMLDivElement>
  ) {
    if (node.is_local) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    setDragId(node.device_id);
    dragOriginRef.current = {
      pointerX: e.clientX,
      pointerY: e.clientY,
      nodeX: node.x,
      nodeY: node.y,
      scale,
      offsetX,
      offsetY,
    };
  }

  function onPointerMove(
    node: ScreenNode,
    e: React.PointerEvent<HTMLDivElement>
  ) {
    if (dragId !== node.device_id || !dragOriginRef.current) return;
    const origin = dragOriginRef.current;
    const dx = (e.clientX - origin.pointerX) / origin.scale;
    const dy = (e.clientY - origin.pointerY) / origin.scale;
    const nextX = Math.round(origin.nodeX + dx);
    const nextY = Math.round(origin.nodeY + dy);
    setSnapshot((prev) => ({
      ...prev,
      screens: prev.screens.map((s) =>
        s.device_id === node.device_id ? { ...s, x: nextX, y: nextY } : s
      ),
    }));
  }

  async function onPointerUp(node: ScreenNode) {
    if (dragId !== node.device_id) return;
    setDragId(null);
    dragOriginRef.current = null;
    try {
      const [snappedX, snappedY] = await invoke<[number, number]>(
        "set_screen_position",
        {
          deviceId: node.device_id,
          x: node.x,
          y: node.y,
          width: node.width,
          height: node.height,
        }
      );
      setSnapshot((prev) => ({
        ...prev,
        screens: prev.screens.map((s) =>
          s.device_id === node.device_id
            ? { ...s, x: snappedX, y: snappedY }
            : s
        ),
      }));
    } catch {
      // Preview mode
    }
  }

  return (
    <main className="app">
      <header className="header">
        <div>
          <div className="title-row">
            <h1>Pliw Hop</h1>
            <span className="muted">
              {snapshot.platform === "macos" ? "macOS" : "Windows"} · :
              {snapshot.port}
            </span>
          </div>
          <p className="subtitle">{t.subtitle}</p>
        </div>
        <div className="actions">
          <button onClick={() => setLang(lang === "th" ? "en" : "th")}>
            {lang === "th" ? "EN" : "ไทย"}
          </button>
          <button
            className={snapshot.sharing_enabled ? "primary" : ""}
            onClick={onToggleSharing}
          >
            {snapshot.sharing_enabled ? t.sharingOn : t.sharingOff}
          </button>
        </div>
      </header>

      {(statusError || snapshot.capture_error) && (
        <div className="card error-text">
          {statusError ?? snapshot.capture_error}
        </div>
      )}

      {snapshot.permissions.platform === "macos" && (
        <section className="card">
          <div className="card-header">
            <h2 className="card-title">{t.permissionsTitle}</h2>
            <div className="actions">
              <button className="primary" onClick={onRequestPermissions}>
                {t.requestPermissions}
              </button>
              <button onClick={refresh}>{t.refresh}</button>
            </div>
          </div>
          <div className="grid-2">
            <div>
              {t.accessibility}:{" "}
              <span
                className={
                  snapshot.permissions.accessibility_granted
                    ? "badge-ok"
                    : "badge-warn"
                }
              >
                {snapshot.permissions.accessibility_granted
                  ? t.granted
                  : t.missing}
              </span>
            </div>
            <div>
              {t.inputMonitoring}:{" "}
              <span
                className={
                  snapshot.permissions.input_monitoring_granted
                    ? "badge-ok"
                    : "badge-warn"
                }
              >
                {snapshot.permissions.input_monitoring_granted
                  ? t.granted
                  : t.missing}
              </span>
            </div>
            <div>
              {t.captureStatus}:{" "}
              <span
                className={snapshot.capture_active ? "badge-ok" : "badge-warn"}
              >
                {snapshot.capture_active ? t.captureActive : t.captureInactive}
              </span>
            </div>
          </div>
        </section>
      )}

      <section className="card">
        <div className="card-header">
          <h2 className="card-title">{t.screenLayout}</h2>
          <button onClick={refresh}>{t.refresh}</button>
        </div>
        <div ref={canvasRef} className="arrangement-canvas">
          {screens.map((node) => {
            const left = offsetX + node.x * scale;
            const top = offsetY + node.y * scale;
            const width = Math.max(node.width * scale, 84);
            const height = Math.max(node.height * scale, 56);
            const isDragging = dragId === node.device_id;
            return (
              <div
                key={node.device_id}
                className={`screen-box ${node.is_local ? "local" : "remote"}${
                  isDragging ? " dragging" : ""
                }`}
                style={{ left, top, width, height }}
                onPointerDown={(e) => onPointerDown(node, e)}
                onPointerMove={(e) => onPointerMove(node, e)}
                onPointerUp={() => onPointerUp(node)}
              >
                <div className="screen-name">
                  {node.device_name}
                  {node.is_local ? ` (${t.thisDevice})` : ""}
                </div>
                <div className="screen-meta">
                  {Math.round(node.width)}×{Math.round(node.height)} ·{" "}
                  {formatAspect(node.width, node.height)}
                </div>
                <div className="screen-meta">
                  {node.platform === "macos" ? "macOS" : "Windows"}
                </div>
              </div>
            );
          })}
        </div>
        <p className="muted" style={{ margin: "6px 0 0" }}>
          {remoteScreens.length === 0 ? t.layoutEmpty : t.layoutHint}
        </p>
        {remoteScreens.map((node) => (
          <div key={`quick-${node.device_id}`} className="quick-bar">
            <span className="screen-name">{node.device_name}</span>
            <div className="actions">
              <button onClick={() => onQuickSnap(node, "left")}>
                {t.snapLeft}
              </button>
              <button onClick={() => onQuickSnap(node, "right")}>
                {t.snapRight}
              </button>
              <button onClick={() => onQuickSnap(node, "top")}>
                {t.snapTop}
              </button>
              <button onClick={() => onQuickSnap(node, "bottom")}>
                {t.snapBottom}
              </button>
            </div>
          </div>
        ))}
      </section>

      <div className="grid-2">
        <section className="card">
          <div className="card-header">
            <h2 className="card-title">{t.pairingPin}</h2>
            <button onClick={onRotatePin}>{t.rotatePin}</button>
          </div>
          <div className="peer-row" style={{ marginBottom: 8 }}>
            <input
              className="pin-input"
              type="text"
              maxLength={16}
              value={customPinDraft}
              onChange={(e) => setCustomPinDraft(e.target.value)}
            />
            <button className="primary" onClick={onSaveCustomPin}>
              {t.savePin}
            </button>
          </div>
          <label className="checkbox-row" style={{ marginBottom: 6 }}>
            <input
              type="checkbox"
              checked={!snapshot.require_pin}
              onChange={(e) => onToggleNoPinMode(e.target.checked)}
            />
            <span>{t.noPinMode}</span>
          </label>
          {snapshot.last_connected_pin && (
            <div className="muted">
              {t.lastPin}: <strong>{snapshot.last_connected_pin}</strong>
            </div>
          )}
        </section>

        <section className="card">
          <div className="card-header">
            <h2 className="card-title">{t.nearbyDevices}</h2>
            <button onClick={refresh}>{t.refresh}</button>
          </div>
          {snapshot.discovered_peers.length === 0 ? (
            <p className="muted">{t.noDevices}</p>
          ) : (
            <ul className="peer-list">
              {snapshot.discovered_peers.map((peer) => {
                const isConnected = snapshot.connected_peer_ids.includes(
                  peer.device_id
                );
                return (
                  <li key={peer.device_id} className="peer-item">
                    <div className="peer-row">
                      <span>{peer.device_name}</span>
                      <span className="muted">
                        {peer.platform} · {peer.screen_width}×
                        {peer.screen_height}
                      </span>
                    </div>
                    <div className="peer-row">
                      {isConnected ? (
                        <>
                          <span className="badge-ok">{t.connected}</span>
                          <div className="actions">
                            <button
                              className="primary"
                              onClick={() => onTestHop(peer.device_id)}
                            >
                              {t.testHop}
                            </button>
                            <button
                              onClick={() => onDisconnectPeer(peer.device_id)}
                            >
                              {t.disconnect}
                            </button>
                          </div>
                        </>
                      ) : (
                        <>
                          <input
                            className="pin-input"
                            type="text"
                            maxLength={16}
                            placeholder={t.pinPlaceholder}
                            value={pinInputs[peer.device_id] ?? ""}
                            onChange={(e) =>
                              setPinInputs((prev) => ({
                                ...prev,
                                [peer.device_id]: e.target.value,
                              }))
                            }
                          />
                          <button
                            className="primary"
                            onClick={() => onConnectPeer(peer.device_id)}
                          >
                            {t.connect}
                          </button>
                        </>
                      )}
                    </div>
                  </li>
                );
              })}
            </ul>
          )}
        </section>
      </div>

      <section className="card">
        <label className="checkbox-row">
          <input
            type="checkbox"
            checked={snapshot.swap_cmd_ctrl}
            onChange={onToggleSwap}
          />
          <span>{t.swapCmdCtrl}</span>
        </label>
        <p className="muted" style={{ marginBottom: 0 }}>
          {t.emergencyHint}
        </p>
      </section>
    </main>
  );
}
