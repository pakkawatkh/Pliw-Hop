import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Lang, strings } from "./i18n";

type Edge = "left" | "right" | "top" | "bottom";

interface DiscoveredPeer {
  device_id: string;
  device_name: string;
  platform: "macos" | "windows";
  host: string;
  port: number;
}

interface PeerPlacement {
  peer_id: string;
  edge: Edge;
}

interface AppSnapshot {
  device_id: string;
  device_name: string;
  platform: "macos" | "windows";
  port: number;
  sharing_enabled: boolean;
  swap_cmd_ctrl: boolean;
  pairing_pin: string;
  permissions: {
    platform: "macos" | "windows";
    accessibility_granted: boolean;
    input_monitoring_granted: boolean;
  };
  primary_display: {
    width: number;
    height: number;
  } | null;
  discovered_peers: DiscoveredPeer[];
  placements: PeerPlacement[];
}

const FALLBACK_SNAPSHOT: AppSnapshot = {
  device_id: "preview",
  device_name: "Pliw Mac",
  platform: "macos",
  port: 24816,
  sharing_enabled: false,
  swap_cmd_ctrl: true,
  pairing_pin: "000000",
  permissions: {
    platform: "macos",
    accessibility_granted: false,
    input_monitoring_granted: false,
  },
  primary_display: { width: 1728, height: 1117 },
  discovered_peers: [],
  placements: [],
};

export function App() {
  const [lang, setLang] = useState<Lang>("th");
  const [snapshot, setSnapshot] = useState<AppSnapshot>(FALLBACK_SNAPSHOT);
  const t = strings[lang];

  async function refresh() {
    try {
      const data = await invoke<AppSnapshot>("get_snapshot");
      setSnapshot(data);
    } catch {
      // Browser preview fallback when Tauri runtime is not attached
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  async function onToggleSharing() {
    const next = !snapshot.sharing_enabled;
    setSnapshot((prev) => ({ ...prev, sharing_enabled: next }));
    try {
      await invoke("toggle_sharing", { enabled: next });
    } catch {
      // Preview mode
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
    try {
      const pin = await invoke<string>("rotate_pin");
      setSnapshot((prev) => ({ ...prev, pairing_pin: pin }));
    } catch {
      // Preview mode
    }
  }

  async function onSetPlacement(edge: Edge, peerId: string) {
    try {
      await invoke("set_peer_placement", {
        edge,
        peerId: peerId || null,
      });
      await refresh();
    } catch {
      // Preview mode
    }
  }

  function placementFor(edge: Edge): string {
    return snapshot.placements.find((p) => p.edge === edge)?.peer_id ?? "";
  }

  const edges: { edge: Edge; label: string; slotClass: string }[] = [
    { edge: "top", label: t.edgeTop, slotClass: "slot slot-top" },
    { edge: "left", label: t.edgeLeft, slotClass: "slot slot-left" },
    { edge: "right", label: t.edgeRight, slotClass: "slot slot-right" },
    { edge: "bottom", label: t.edgeBottom, slotClass: "slot slot-bottom" },
  ];

  return (
    <main className="app">
      <header className="header">
        <div>
          <div className="title-row">
            <h1>Pliw Hop</h1>
            <span className="muted">
              {snapshot.platform === "macos" ? "macOS" : "Windows"} · :{snapshot.port}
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

      {snapshot.permissions.platform === "macos" && (
        <section className="card">
          <div className="card-header">
            <h2 className="card-title">{t.permissionsTitle}</h2>
            <button onClick={refresh}>{t.refresh}</button>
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
          </div>
        </section>
      )}

      <section className="card">
        <div className="card-header">
          <h2 className="card-title">{t.screenLayout}</h2>
        </div>
        <div className="layout-grid">
          {edges.map(({ edge, label, slotClass }) => (
            <div key={edge} className={slotClass}>
              <label>{label}</label>
              <select
                value={placementFor(edge)}
                onChange={(e) => onSetPlacement(edge, e.target.value)}
              >
                <option value="">{t.none}</option>
                {snapshot.discovered_peers.map((peer) => (
                  <option key={peer.device_id} value={peer.device_id}>
                    {peer.device_name} ({peer.platform})
                  </option>
                ))}
              </select>
            </div>
          ))}
          <div className="slot-center">
            <div>{snapshot.device_name}</div>
            <div className="muted">
              {t.thisDevice}
              {snapshot.primary_display
                ? ` · ${snapshot.primary_display.width}×${snapshot.primary_display.height}`
                : ""}
            </div>
          </div>
        </div>
      </section>

      <div className="grid-2">
        <section className="card">
          <div className="card-header">
            <h2 className="card-title">{t.pairingPin}</h2>
            <button onClick={onRotatePin}>{t.rotatePin}</button>
          </div>
          <div className="pin-value">{snapshot.pairing_pin}</div>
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
              {snapshot.discovered_peers.map((peer) => (
                <li key={peer.device_id} className="peer-item">
                  <span>{peer.device_name}</span>
                  <span className="muted">
                    {peer.platform} · {peer.host}
                  </span>
                </li>
              ))}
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
