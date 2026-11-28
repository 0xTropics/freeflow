import { useCallback, useEffect, useState } from "react";
import { ArrowUpCircle, RefreshCw, Settings, ShieldCheck, Smartphone, X, Zap } from "lucide-react";
import { freeflowApi, type AvailableUpdate } from "./api";
import { BrandMark } from "./components/BrandMark";
import { DevicesView } from "./components/DevicesView";
import { FeedView } from "./components/FeedView";
import { OnboardingView } from "./components/OnboardingView";
import { SettingsView } from "./components/SettingsView";
import type { AppStateDto } from "./types";

type Tab = "feed" | "devices" | "settings";

export default function App() {
  const [state, setState] = useState<AppStateDto | null>(null);
  const [tab, setTab] = useState<Tab>("feed");
  const [toast, setToast] = useState<{ msg: string; isError: boolean } | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [pendingRecoveryKey, setPendingRecoveryKey] = useState<string | null>(null);
  const [availableUpdate, setAvailableUpdate] = useState<AvailableUpdate | null>(null);

  // Live ticking clipboard auto-clear countdown
  const [clearTotalSecs, setClearTotalSecs] = useState(0);
  const [clearRemainingSecs, setClearRemainingSecs] = useState(0);

  const notify = useCallback((msg: string, isError = false) => {
    setToast({ msg, isError });
    window.setTimeout(() => {
      setToast((prev) => (prev?.msg === msg ? null : prev));
    }, 3200);
  }, []);

  const refreshState = useCallback(async () => {
    try {
      const next = await freeflowApi.getState();
      setState(next);
    } catch (err) {
      notify(String(err), true);
    }
  }, [notify]);

  useEffect(() => {
    void refreshState();
  }, [refreshState]);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void freeflowApi
        .checkForUpdate()
        .then((u) => {
          if (u) setAvailableUpdate(u);
        })
        .catch(() => {
          // Offline or no update manifest published yet; ignore silently.
        });
    }, 5000);
    return () => window.clearTimeout(timer);
  }, []);

  useEffect(() => {
    if (clearRemainingSecs <= 0) return;
    const timer = window.setInterval(() => {
      setClearRemainingSecs((prev) => {
        if (prev <= 1) {
          setClearTotalSecs(0);
          return 0;
        }
        return prev - 1;
      });
    }, 1000);
    return () => window.clearInterval(timer);
  }, [clearRemainingSecs]);

  useEffect(() => {
    let unlistenMesh: (() => void) | undefined;
    let unlistenDrop: (() => void) | undefined;

    void freeflowApi
      .onMeshUpdated(() => {
        void refreshState();
      })
      .then((fn) => {
        unlistenMesh = fn;
      });

    void freeflowApi
      .onFileDrop(async (paths) => {
        try {
          for (const p of paths) {
            await freeflowApi.postFile(p, false);
          }
          notify(`Dropped & encrypted ${paths.length} file(s)`);
          await refreshState();
        } catch (err) {
          notify(String(err), true);
        }
      })
      .then((fn) => {
        unlistenDrop = fn;
      });

    return () => {
      unlistenMesh?.();
      unlistenDrop?.();
    };
  }, [notify, refreshState]);

  function handleCopied(autoClearSecs: number) {
    if (autoClearSecs > 0) {
      setClearTotalSecs(autoClearSecs);
      setClearRemainingSecs(autoClearSecs);
    } else {
      notify("Copied to OS clipboard");
    }
  }

  async function handleClearNow() {
    try {
      await freeflowApi.clearClipboardNow();
      setClearRemainingSecs(0);
      setClearTotalSecs(0);
      notify("Clipboard wiped immediately");
    } catch (err) {
      notify(String(err), true);
    }
  }

  async function handleSyncClick() {
    setSyncing(true);
    try {
      const next = await freeflowApi.syncNow();
      setState(next);
    } catch (err) {
      notify(String(err), true);
    } finally {
      setSyncing(false);
    }
  }

  if (!state) {
    return (
      <div className="h-screen flex items-center justify-center bg-[#09090B] text-zinc-400 text-xs">
        Loading FreeFlow...
      </div>
    );
  }

  const isReady = state.initialized && !pendingRecoveryKey;

  const presenceLabel =
    state.connectedPeersCount === 0
      ? "Standby · Local"
      : state.connectedPeersCount === 1
        ? `Connected · ${state.onlinePeerNames[0]}`
        : `Connected · ${state.connectedPeersCount} peers`;

  return (
    <div
      className="h-screen flex flex-col bg-[#09090B] text-zinc-100 select-none overflow-hidden"
      style={{
        backgroundImage:
          "radial-gradient(ellipse 80% 35% at 50% -10%, rgba(16, 185, 129, 0.12), transparent)",
      }}
    >
      {/* Top Bar */}
      <header className="px-3.5 py-2.5 border-b border-white/[0.07] flex items-center justify-between">
        <div className="flex items-center gap-2.5 min-w-0">
          <BrandMark className="w-7 h-7 shrink-0" />
          <div className="min-w-0">
            <div className="text-xs font-semibold tracking-tight leading-none">FreeFlow</div>
            {isReady ? (
              <div className="flex items-center gap-1.5 mt-1">
                <span
                  className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                    state.connectedPeersCount > 0
                      ? "bg-emerald-400 shadow-[0_0_6px_rgba(52,211,153,0.9)]"
                      : "bg-zinc-500"
                  }`}
                />
                <span className="text-[10px] text-zinc-400 truncate">{presenceLabel}</span>
              </div>
            ) : (
              <div className="text-[10px] text-zinc-400 mt-1">Setup</div>
            )}
          </div>
        </div>

        {isReady && (
          <div className="flex items-center gap-1.5 shrink-0">
            {availableUpdate && (
              <button
                type="button"
                onClick={() => setTab("settings")}
                className="flex items-center gap-1 px-2 py-1 rounded-md bg-emerald-500/15 hover:bg-emerald-500/25 border border-emerald-500/35 text-[11px] font-medium text-emerald-300 transition tabular-nums"
                title={`Update available: v${availableUpdate.version}`}
              >
                <ArrowUpCircle className="w-3 h-3" />
                v{availableUpdate.version}
              </button>
            )}
            <button
              type="button"
              onClick={handleSyncClick}
              disabled={syncing}
              className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-[#121215] hover:bg-[#1A1A20] border border-white/[0.08] text-[11px] text-zinc-300 transition"
              title="Sync with Tailscale mesh"
            >
              <RefreshCw className={`w-3 h-3 ${syncing ? "animate-spin text-emerald-400" : ""}`} />
              Sync
            </button>
          </div>
        )}
      </header>

      {/* Main Content */}
      <main className="flex-1 min-h-0">
        {!isReady ? (
          <OnboardingView
            initialDeviceName={state.deviceName}
            initialBindAddr={state.bindAddr}
            initialAdvertiseAddr={state.advertiseAddrs[0] ?? ""}
            pendingRecoveryKey={pendingRecoveryKey}
            onRecoveryKeyCreated={(key, next) => {
              setPendingRecoveryKey(key);
              setState(next);
            }}
            onRecoveryConfirmed={() => setPendingRecoveryKey(null)}
            onReady={(next) => setState(next)}
            onNotify={notify}
          />
        ) : tab === "feed" ? (
          <FeedView
            items={state.items}
            autoClearSecs={state.clipboardAutoClearSecs}
            onRefresh={refreshState}
            onCopied={handleCopied}
            onNotify={notify}
          />
        ) : tab === "devices" ? (
          <DevicesView
            peers={state.peers}
            currentEpoch={state.currentEpoch}
            onRefresh={refreshState}
            onNotify={notify}
          />
        ) : (
          <SettingsView
            state={state}
            availableUpdate={availableUpdate}
            onUpdateFound={setAvailableUpdate}
            onUpdated={setState}
            onNotify={notify}
          />
        )}
      </main>

      {/* Live Clipboard Auto-Clear Countdown */}
      {clearRemainingSecs > 0 && clearTotalSecs > 0 && (
        <div className="mx-3 mb-2 rounded-lg bg-[#121215] border border-emerald-500/35 overflow-hidden shadow-lg">
          <div className="px-3 py-1.5 flex items-center justify-between gap-2 text-[11px]">
            <div className="flex items-center gap-1.5 text-emerald-300 font-medium">
              <ShieldCheck className="w-3.5 h-3.5 shrink-0" />
              <span>
                Clipboard clears in <span className="font-mono">{clearRemainingSecs}s</span>
              </span>
            </div>
            <button
              type="button"
              onClick={handleClearNow}
              className="flex items-center gap-1 px-2 py-0.5 rounded bg-emerald-500/15 hover:bg-emerald-500/25 text-emerald-200 font-medium transition"
            >
              <X className="w-3 h-3" />
              Clear now
            </button>
          </div>
          <div className="h-0.5 bg-zinc-800">
            <div
              className="h-full bg-emerald-400 transition-all duration-1000 ease-linear"
              style={{ width: `${Math.round((clearRemainingSecs / clearTotalSecs) * 100)}%` }}
            />
          </div>
        </div>
      )}

      {/* Toast */}
      {toast && (
        <div
          className={`mx-3 mb-2 px-3 py-1.5 rounded-lg text-[11px] font-medium border shadow-lg ${
            toast.isError
              ? "bg-rose-950/90 border-rose-500/40 text-rose-200"
              : "bg-[#121215]/95 border-emerald-500/35 text-emerald-200"
          }`}
        >
          {toast.msg}
        </div>
      )}

      {/* Bottom Tab Bar */}
      {isReady && (
        <nav className="grid grid-cols-3 border-t border-white/[0.07] bg-[#09090B]">
          <button
            type="button"
            onClick={() => setTab("feed")}
            className={`py-2 flex flex-col items-center gap-0.5 text-[10px] font-medium transition ${
              tab === "feed" ? "text-emerald-400" : "text-zinc-500 hover:text-zinc-200"
            }`}
          >
            <Zap className="w-3.5 h-3.5" />
            Feed
          </button>
          <button
            type="button"
            onClick={() => setTab("devices")}
            className={`py-2 flex flex-col items-center gap-0.5 text-[10px] font-medium transition ${
              tab === "devices" ? "text-emerald-400" : "text-zinc-500 hover:text-zinc-200"
            }`}
          >
            <Smartphone className="w-3.5 h-3.5" />
            Devices
          </button>
          <button
            type="button"
            onClick={() => setTab("settings")}
            className={`py-2 flex flex-col items-center gap-0.5 text-[10px] font-medium transition ${
              tab === "settings" ? "text-emerald-400" : "text-zinc-500 hover:text-zinc-200"
            }`}
          >
            <Settings className="w-3.5 h-3.5" />
            Settings
          </button>
        </nav>
      )}
    </div>
  );
}
