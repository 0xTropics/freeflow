import { useCallback, useEffect, useState } from "react";
import { RefreshCw, Settings, Shield, Smartphone, Zap } from "lucide-react";
import { freeflowApi } from "./api";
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
    let unlistenMesh: (() => void) | undefined;
    let unlistenDrop: (() => void) | undefined;

    void freeflowApi.onMeshUpdated(() => {
      void refreshState();
    }).then((fn) => {
      unlistenMesh = fn;
    });

    void freeflowApi.onFileDrop(async (paths) => {
      try {
        for (const p of paths) {
          await freeflowApi.postFile(p, false);
        }
        notify(`Dropped & encrypted ${paths.length} file(s)`);
        await refreshState();
      } catch (err) {
        notify(String(err), true);
      }
    }).then((fn) => {
      unlistenDrop = fn;
    });

    return () => {
      unlistenMesh?.();
      unlistenDrop?.();
    };
  }, [notify, refreshState]);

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
      <div className="h-screen flex items-center justify-center bg-slate-950 text-slate-400 text-xs">
        Loading FreeFlow...
      </div>
    );
  }

  return (
    <div className="h-screen flex flex-col bg-slate-950 text-slate-100 select-none overflow-hidden">
      {/* Top Bar */}
      <header className="px-3.5 py-2.5 border-b border-slate-800/80 flex items-center justify-between bg-slate-950/90">
        <div className="flex items-center gap-2">
          <div className="w-6 h-6 rounded-md bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400">
            <Shield className="w-3.5 h-3.5" />
          </div>
          <div>
            <div className="text-xs font-semibold leading-none">FreeFlow</div>
            <div className="text-[10px] text-slate-400 mt-0.5">
              {state.initialized ? `${state.deviceName} · E2EE` : "Setup"}
            </div>
          </div>
        </div>

        {state.initialized && (
          <button
            type="button"
            onClick={handleSyncClick}
            disabled={syncing}
            className="flex items-center gap-1 px-2 py-1 rounded-md bg-slate-900 hover:bg-slate-800 border border-slate-800 text-[11px] text-slate-300 transition"
            title="Sync with Tailscale mesh"
          >
            <RefreshCw className={`w-3 h-3 ${syncing ? "animate-spin text-emerald-400" : ""}`} />
            Sync
          </button>
        )}
      </header>

      {/* Main Content */}
      <main className="flex-1 min-h-0">
        {!state.initialized ? (
          <OnboardingView
            initialDeviceName={state.deviceName}
            initialBindAddr={state.bindAddr}
            initialAdvertiseAddr={state.advertiseAddrs[0] ?? ""}
            onReady={(next) => setState(next)}
            onNotify={notify}
          />
        ) : tab === "feed" ? (
          <FeedView
            items={state.items}
            autoClearSecs={state.clipboardAutoClearSecs}
            onRefresh={refreshState}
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
          <SettingsView state={state} onUpdated={setState} onNotify={notify} />
        )}
      </main>

      {/* Toast */}
      {toast && (
        <div
          className={`mx-3 mb-2 px-3 py-1.5 rounded-lg text-[11px] font-medium border shadow-lg ${
            toast.isError
              ? "bg-rose-950/90 border-rose-500/40 text-rose-200"
              : "bg-slate-900/95 border-emerald-500/40 text-emerald-200"
          }`}
        >
          {toast.msg}
        </div>
      )}

      {/* Bottom Tab Bar */}
      {state.initialized && (
        <nav className="grid grid-cols-3 border-t border-slate-800/80 bg-slate-950">
          <button
            type="button"
            onClick={() => setTab("feed")}
            className={`py-2 flex flex-col items-center gap-0.5 text-[10px] font-medium transition ${
              tab === "feed" ? "text-emerald-400" : "text-slate-400 hover:text-slate-200"
            }`}
          >
            <Zap className="w-3.5 h-3.5" />
            Feed
          </button>
          <button
            type="button"
            onClick={() => setTab("devices")}
            className={`py-2 flex flex-col items-center gap-0.5 text-[10px] font-medium transition ${
              tab === "devices" ? "text-emerald-400" : "text-slate-400 hover:text-slate-200"
            }`}
          >
            <Smartphone className="w-3.5 h-3.5" />
            Devices
          </button>
          <button
            type="button"
            onClick={() => setTab("settings")}
            className={`py-2 flex flex-col items-center gap-0.5 text-[10px] font-medium transition ${
              tab === "settings" ? "text-emerald-400" : "text-slate-400 hover:text-slate-200"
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
