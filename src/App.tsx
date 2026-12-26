import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Lang, strings } from "./i18n";

interface MonitorInfo {
  id: number;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  is_primary: boolean;
}

interface DiscoveredPeer {
  device_id: string;
  device_name: string;
  platform: "macos" | "windows";
  host: string;
  port: number;
  screen_width: number;
  screen_height: number;
  monitors: MonitorInfo[];
}

interface KnownPeer {
  device_id: string;
  device_name: string;
  platform: "macos" | "windows";
  last_host: string;
  last_port: number;
  auto_connect: boolean;
  monitors: MonitorInfo[];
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
  monitors: MonitorInfo[];
}

interface AppSnapshot {
  device_id: string;
  device_name: string;
  platform: "macos" | "windows";
  port: number;
  sharing_enabled: boolean;
  swap_cmd_ctrl: boolean;
  sync_clipboard: boolean;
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
  local_monitors: MonitorInfo[];
  discovered_peers: DiscoveredPeer[];
  known_peers: KnownPeer[];
  trusted_peer_ids: string[];
  connected_peer_ids: string[];
  screens: ScreenNode[];
}

interface UnifiedPeer {
  device_id: string;
  device_name: string;
  platform: "macos" | "windows";
  host: string;
  port: number;
  monitors: MonitorInfo[];
  is_online: boolean;
  is_connected: boolean;
  is_trusted: boolean;
  is_known: boolean;
  auto_connect: boolean;
}

const FALLBACK_SNAPSHOT: AppSnapshot = {
  device_id: "preview",
  device_name: "Pliw Mac",
  platform: "macos",
  port: 24816,
  sharing_enabled: false,
  swap_cmd_ctrl: true,
  sync_clipboard: true,
  pairing_pin: "000000",
  require_pin: true,
  last_connected_pin: null,
  permissions: {
    platform: "macos",
    accessibility_granted: true,
    input_monitoring_granted: true,
  },
  capture_active: false,
  capture_error: null,
  control_owner: "local",
  primary_display: { width: 1728, height: 1117 },
  local_monitors: [
    {
      id: 1,
      name: "Display 1",
      x: 0,
      y: 0,
      width: 1728,
      height: 1117,
      is_primary: true,
    },
  ],
  discovered_peers: [],
  known_peers: [],
  trusted_peer_ids: [],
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
      monitors: [
        {
          id: 1,
          name: "Display 1",
          x: 0,
          y: 0,
          width: 1728,
          height: 1117,
          is_primary: true,
        },
      ],
    },
  ],
};

function getNodeMonitors(node: ScreenNode): MonitorInfo[] {
  if (node.monitors && node.monitors.length > 0) {
    return node.monitors;
  }
  return [
    {
      id: 1,
      name: "Display 1",
      x: 0,
      y: 0,
      width: Math.round(node.width),
      height: Math.round(node.height),
      is_primary: true,
    },
  ];
}

export function App() {
  const [lang, setLang] = useState<Lang>("th");
  const [snapshot, setSnapshot] = useState<AppSnapshot>(FALLBACK_SNAPSHOT);
  const [dragId, setDragId] = useState<string | null>(null);
  const [canvasW, setCanvasW] = useState<number>(720);
  const [customPinDraft, setCustomPinDraft] = useState<string>("");
  const [copiedPin, setCopiedPin] = useState<boolean>(false);
  const [pinInputs, setPinInputs] = useState<Record<string, string>>({});
  const [busyPeerId, setBusyPeerId] = useState<string | null>(null);
  const [showManualIp, setShowManualIp] = useState<boolean>(false);
  const [manualHost, setManualHost] = useState<string>("");
  const [manualPort, setManualPort] = useState<string>("24816");
  const [manualPin, setManualPin] = useState<string>("");
  const [statusError, setStatusError] = useState<string | null>(null);

  const canvasRef = useRef<HTMLDivElement | null>(null);
  const dragIdRef = useRef<string | null>(null);
  const isSavingPosRef = useRef<boolean>(false);
  const dragPosRef = useRef<{ deviceId: string; x: number; y: number } | null>(
    null
  );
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
    if (dragIdRef.current || isSavingPosRef.current) return;
    try {
      const data = await invoke<AppSnapshot>("get_snapshot");
      if (dragIdRef.current || isSavingPosRef.current) return;
      setSnapshot(data);
      setCustomPinDraft((prev) => (prev === "" ? data.pairing_pin : prev));
    } catch {
      // Browser preview fallback when Tauri runtime is not attached
    }
  }

  useEffect(() => {
    refresh();
    const timer = window.setInterval(() => {
      refresh();
    }, 2500);
    return () => window.clearInterval(timer);
  }, []);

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

  async function onToggleClipboard() {
    const next = !snapshot.sync_clipboard;
    setSnapshot((prev) => ({ ...prev, sync_clipboard: next }));
    try {
      await invoke("set_sync_clipboard", { enabled: next });
    } catch {
      // Preview mode
    }
  }

  async function onCopyPin() {
    try {
      await navigator.clipboard.writeText(snapshot.pairing_pin);
      setCopiedPin(true);
      window.setTimeout(() => setCopiedPin(false), 1500);
    } catch {
      // Ignore clipboard permission errors in preview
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
    setBusyPeerId(deviceId);
    const pin = (pinInputs[deviceId] ?? "").trim();
    try {
      await invoke("connect_peer", { deviceId, pin });
      await refresh();
    } catch (err) {
      setStatusError(String(err));
    } finally {
      setBusyPeerId(null);
    }
  }

  async function onConnectManual() {
    setStatusError(null);
    const host = manualHost.trim();
    const port = parseInt(manualPort, 10) || 24816;
    if (!host) return;
    setBusyPeerId("manual");
    try {
      await invoke("connect_manual", {
        host,
        port,
        pin: manualPin.trim(),
      });
      setShowManualIp(false);
      setManualPin("");
      await refresh();
    } catch (err) {
      setStatusError(String(err));
    } finally {
      setBusyPeerId(null);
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

  async function onForgetPeer(deviceId: string) {
    setStatusError(null);
    try {
      await invoke("forget_peer", { deviceId });
      await refresh();
    } catch (err) {
      setStatusError(String(err));
    }
  }

  async function onToggleAutoConnect(deviceId: string, enabled: boolean) {
    setStatusError(null);
    setSnapshot((prev) => ({
      ...prev,
      known_peers: prev.known_peers.map((k) =>
        k.device_id === deviceId ? { ...k, auto_connect: enabled } : k
      ),
    }));
    try {
      await invoke("set_auto_connect", { deviceId, enabled });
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

  async function commitPosition(
    node: ScreenNode,
    x: number,
    y: number
  ): Promise<void> {
    isSavingPosRef.current = true;
    try {
      const [snappedX, snappedY] = await invoke<[number, number]>(
        "set_screen_position",
        {
          deviceId: node.device_id,
          x: Math.round(x),
          y: Math.round(y),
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
    } finally {
      isSavingPosRef.current = false;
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
    await commitPosition(node, targetX, targetY);
  }

  const canvasH = 260;
  const pad = 28;
  const screens = snapshot.screens;
  const remoteScreens = screens.filter((s) => !s.is_local);

  // Compute viewport transform from true monitor bounds; lock while dragging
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
      0.115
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
    dragIdRef.current = node.device_id;
    setDragId(node.device_id);
    dragPosRef.current = { deviceId: node.device_id, x: node.x, y: node.y };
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
    if (dragIdRef.current !== node.device_id || !dragOriginRef.current) return;
    const origin = dragOriginRef.current;
    const dx = (e.clientX - origin.pointerX) / origin.scale;
    const dy = (e.clientY - origin.pointerY) / origin.scale;
    const nextX = Math.round(origin.nodeX + dx);
    const nextY = Math.round(origin.nodeY + dy);
    dragPosRef.current = { deviceId: node.device_id, x: nextX, y: nextY };
    setSnapshot((prev) => ({
      ...prev,
      screens: prev.screens.map((s) =>
        s.device_id === node.device_id ? { ...s, x: nextX, y: nextY } : s
      ),
    }));
  }

  async function finishDrag(
    node: ScreenNode,
    e: React.PointerEvent<HTMLDivElement>
  ) {
    if (dragIdRef.current !== node.device_id) return;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    const finalPos = dragPosRef.current ?? {
      deviceId: node.device_id,
      x: node.x,
      y: node.y,
    };
    dragIdRef.current = null;
    dragOriginRef.current = null;
    dragPosRef.current = null;
    setDragId(null);
    await commitPosition(node, finalPos.x, finalPos.y);
  }

  // Merge discovered LAN peers + remembered peers into one unified list
  const unifiedPeers: UnifiedPeer[] = (() => {
    const map = new Map<string, UnifiedPeer>();
    for (const kp of snapshot.known_peers) {
      map.set(kp.device_id, {
        device_id: kp.device_id,
        device_name: kp.device_name,
        platform: kp.platform,
        host: kp.last_host,
        port: kp.last_port,
        monitors: kp.monitors ?? [],
        is_online: false,
        is_connected: snapshot.connected_peer_ids.includes(kp.device_id),
        is_trusted: snapshot.trusted_peer_ids.includes(kp.device_id),
        is_known: true,
        auto_connect: kp.auto_connect,
      });
    }
    for (const dp of snapshot.discovered_peers) {
      const existing = map.get(dp.device_id);
      map.set(dp.device_id, {
        device_id: dp.device_id,
        device_name: dp.device_name,
        platform: dp.platform,
        host: dp.host,
        port: dp.port,
        monitors: dp.monitors?.length ? dp.monitors : existing?.monitors ?? [],
        is_online: true,
        is_connected: snapshot.connected_peer_ids.includes(dp.device_id),
        is_trusted: snapshot.trusted_peer_ids.includes(dp.device_id),
        is_known: Boolean(existing),
        auto_connect: existing?.auto_connect ?? true,
      });
    }
    return Array.from(map.values()).sort((a, b) => {
      if (a.is_connected !== b.is_connected) return a.is_connected ? -1 : 1;
      if (a.is_online !== b.is_online) return a.is_online ? -1 : 1;
      return a.device_name.localeCompare(b.device_name);
    });
  })();

  const missingMacPerms =
    snapshot.permissions.platform === "macos" &&
    (!snapshot.permissions.accessibility_granted ||
      !snapshot.permissions.input_monitoring_granted);

  const connectedCount = snapshot.connected_peer_ids.length;

  return (
    <main className="app">
      <header className="header">
        <div>
          <div className="title-row">
            <h1>Pliw Hop</h1>
            <span className={`status-pill${connectedCount > 0 ? " ok" : ""}`}>
              <span className="status-dot" />
              {connectedCount > 0
                ? `${t.statusConnected} (${connectedCount})`
                : t.statusStandby}
            </span>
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
        <div className="card card-warn error-text">
          {statusError ?? snapshot.capture_error}
        </div>
      )}

      {missingMacPerms && (
        <section className="card card-warn">
          <div className="card-header" style={{ marginBottom: 6 }}>
            <h2 className="card-title">{t.permissionsTitle}</h2>
            <div className="actions">
              <button className="primary small" onClick={onRequestPermissions}>
                {t.requestPermissions}
              </button>
              <button className="small" onClick={refresh}>
                {t.refresh}
              </button>
            </div>
          </div>
          <div className="actions">
            <span>
              {t.accessibility}:{" "}
              <strong
                className={
                  snapshot.permissions.accessibility_granted
                    ? "badge-ok"
                    : "badge-warn"
                }
              >
                {snapshot.permissions.accessibility_granted
                  ? t.granted
                  : t.missing}
              </strong>
            </span>
            <span>
              {t.inputMonitoring}:{" "}
              <strong
                className={
                  snapshot.permissions.input_monitoring_granted
                    ? "badge-ok"
                    : "badge-warn"
                }
              >
                {snapshot.permissions.input_monitoring_granted
                  ? t.granted
                  : t.missing}
              </strong>
            </span>
          </div>
        </section>
      )}

      <section className="card">
        <div className="card-header">
          <h2 className="card-title">
            {t.screenLayout}{" "}
            <span className="muted">
              ({snapshot.local_monitors.length} {t.displaysUnit})
            </span>
          </h2>
          <button className="small" onClick={refresh}>
            {t.refresh}
          </button>
        </div>

        <div ref={canvasRef} className="arrangement-canvas">
          {screens.map((node) => {
            const monitors = getNodeMonitors(node);
            const isDragging = dragId === node.device_id;
            return (
              <div key={node.device_id} className="device-group">
                {monitors.map((mon, idx) => {
                  const left = offsetX + (node.x + mon.x) * scale;
                  const top = offsetY + (node.y + mon.y) * scale;
                  const width = Math.max(mon.width * scale, 24);
                  const height = Math.max(mon.height * scale, 20);
                  const showDetails = width >= 96 && height >= 48;
                  return (
                    <div
                      key={`${node.device_id}-mon-${mon.id}-${idx}`}
                      className={`monitor-box ${
                        node.is_local ? "local" : "remote"
                      }${isDragging ? " dragging" : ""}`}
                      style={{ left, top, width, height }}
                      onPointerDown={(e) => onPointerDown(node, e)}
                      onPointerMove={(e) => onPointerMove(node, e)}
                      onPointerUp={(e) => finishDrag(node, e)}
                      onPointerCancel={(e) => finishDrag(node, e)}
                      title={`${node.device_name} · ${mon.name} (${mon.width}×${mon.height})`}
                    >
                      <div className="monitor-badge">
                        {monitors.length > 1
                          ? `${idx + 1}${mon.is_primary ? " ★" : ""}`
                          : node.platform === "macos"
                          ? "macOS"
                          : "Windows"}
                      </div>
                      <div className="screen-name">
                        {idx === 0
                          ? `${node.device_name}${
                              node.is_local ? ` (${t.thisDevice})` : ""
                            }`
                          : mon.name}
                      </div>
                      {showDetails && (
                        <div className="screen-meta">
                          {mon.width}×{mon.height}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            );
          })}
        </div>

        <p className="muted" style={{ margin: "8px 0 0" }}>
          {remoteScreens.length === 0 ? t.layoutEmpty : t.layoutHint}
        </p>

        {remoteScreens.map((node) => {
          const count = getNodeMonitors(node).length;
          return (
            <div key={`quick-${node.device_id}`} className="quick-bar">
              <span className="screen-name">
                {node.device_name}{" "}
                <span className="muted">
                  ({count} {t.displaysUnit})
                </span>
              </span>
              <div className="actions">
                <button
                  className="small"
                  onClick={() => onQuickSnap(node, "left")}
                >
                  {t.snapLeft}
                </button>
                <button
                  className="small"
                  onClick={() => onQuickSnap(node, "right")}
                >
                  {t.snapRight}
                </button>
                <button
                  className="small"
                  onClick={() => onQuickSnap(node, "top")}
                >
                  {t.snapTop}
                </button>
                <button
                  className="small"
                  onClick={() => onQuickSnap(node, "bottom")}
                >
                  {t.snapBottom}
                </button>
              </div>
            </div>
          );
        })}
      </section>

      <section className="card">
        <div className="card-header">
          <h2 className="card-title">{t.devicesTitle}</h2>
          <div className="actions">
            <button
              className="small"
              onClick={() => setShowManualIp((v) => !v)}
            >
              {t.connectByIp}
            </button>
            <button className="small" onClick={refresh}>
              {t.refresh}
            </button>
          </div>
        </div>

        {showManualIp && (
          <div className="manual-bar">
            <input
              className="text-input host-input"
              type="text"
              placeholder={t.hostPlaceholder}
              value={manualHost}
              onChange={(e) => setManualHost(e.target.value)}
            />
            <input
              className="text-input port-input"
              type="text"
              value={manualPort}
              onChange={(e) => setManualPort(e.target.value)}
            />
            <input
              className="text-input pin-input"
              type="text"
              maxLength={16}
              placeholder={t.pinPlaceholder}
              value={manualPin}
              onChange={(e) => setManualPin(e.target.value)}
            />
            <button
              className="primary small"
              disabled={busyPeerId === "manual"}
              onClick={onConnectManual}
            >
              {busyPeerId === "manual" ? t.connecting : t.connect}
            </button>
          </div>
        )}

        {unifiedPeers.length === 0 ? (
          <p className="muted" style={{ margin: 0 }}>
            {t.noDevices}
          </p>
        ) : (
          <ul className="peer-list">
            {unifiedPeers.map((peer) => {
              const monCount = Math.max(peer.monitors.length, 1);
              const isBusy = busyPeerId === peer.device_id;
              return (
                <li
                  key={peer.device_id}
                  className={`peer-item${peer.is_connected ? " connected" : ""}`}
                >
                  <div className="peer-row">
                    <div className="peer-title">
                      <span>{peer.device_name}</span>
                      <span className="tag">
                        {peer.platform === "macos" ? "macOS" : "Windows"} ·{" "}
                        {monCount} {t.displaysUnit}
                      </span>
                      {peer.is_connected ? (
                        <span className="tag ok">{t.connected}</span>
                      ) : peer.is_trusted || peer.is_known ? (
                        <span className="tag accent">
                          {peer.is_online ? t.trusted : t.offline}
                        </span>
                      ) : null}
                    </div>
                    <span className="muted">
                      {peer.host}:{peer.port}
                    </span>
                  </div>

                  <div className="peer-row">
                    {peer.is_known ? (
                      <label className="checkbox-row">
                        <input
                          type="checkbox"
                          checked={peer.auto_connect}
                          onChange={(e) =>
                            onToggleAutoConnect(
                              peer.device_id,
                              e.target.checked
                            )
                          }
                        />
                        <span>{t.autoConnect}</span>
                      </label>
                    ) : (
                      <span />
                    )}

                    <div className="actions">
                      {peer.is_connected ? (
                        <>
                          <button
                            className="primary small"
                            onClick={() => onTestHop(peer.device_id)}
                          >
                            {t.testHop}
                          </button>
                          <button
                            className="small"
                            onClick={() => onDisconnectPeer(peer.device_id)}
                          >
                            {t.disconnect}
                          </button>
                        </>
                      ) : (
                        <>
                          {!peer.is_trusted && (
                            <input
                              className="text-input pin-input"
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
                          )}
                          <button
                            className="primary small"
                            disabled={isBusy}
                            onClick={() => onConnectPeer(peer.device_id)}
                          >
                            {isBusy
                              ? t.connecting
                              : peer.is_trusted
                              ? t.reconnect
                              : t.connect}
                          </button>
                        </>
                      )}
                      {peer.is_known && (
                        <button
                          className="ghost-danger small"
                          onClick={() => onForgetPeer(peer.device_id)}
                        >
                          {t.forget}
                        </button>
                      )}
                    </div>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </section>

      <div className="grid-2">
        <section className="card stack-sm">
          <div className="card-header" style={{ marginBottom: 0 }}>
            <h2 className="card-title">{t.pairingPin}</h2>
            <div className="actions">
              <button className="small" onClick={onCopyPin}>
                {copiedPin ? t.copied : t.copyPin}
              </button>
              <button className="small" onClick={onRotatePin}>
                {t.rotatePin}
              </button>
            </div>
          </div>
          <div className="actions">
            <input
              className="text-input pin-input"
              type="text"
              maxLength={16}
              value={customPinDraft}
              onChange={(e) => setCustomPinDraft(e.target.value)}
            />
            <button className="primary small" onClick={onSaveCustomPin}>
              {t.savePin}
            </button>
          </div>
          <label className="checkbox-row">
            <input
              type="checkbox"
              checked={!snapshot.require_pin}
              onChange={(e) => onToggleNoPinMode(e.target.checked)}
            />
            <span>{t.noPinMode}</span>
          </label>
        </section>

        <section className="card stack-sm">
          <h2 className="card-title">{t.preferencesTitle}</h2>
          <label className="checkbox-row">
            <input
              type="checkbox"
              checked={snapshot.swap_cmd_ctrl}
              onChange={onToggleSwap}
            />
            <span>{t.swapCmdCtrl}</span>
          </label>
          <label className="checkbox-row">
            <input
              type="checkbox"
              checked={snapshot.sync_clipboard}
              onChange={onToggleClipboard}
            />
            <span>{t.syncClipboard}</span>
          </label>
          <div className="muted">{t.emergencyHint}</div>
        </section>
      </div>
    </main>
  );
}
