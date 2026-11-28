import { useEffect, useState } from "react";
import { ArrowUpCircle, RefreshCw, Save } from "lucide-react";
import { freeflowApi, type AvailableUpdate } from "../api";
import type { AppStateDto } from "../types";

interface Props {
  state: AppStateDto;
  availableUpdate: AvailableUpdate | null;
  onUpdateFound: (update: AvailableUpdate | null) => void;
  onUpdated: (next: AppStateDto) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function SettingsView({
  state,
  availableUpdate,
  onUpdateFound,
  onUpdated,
  onNotify,
}: Props) {
  const [autoClear, setAutoClear] = useState(state.clipboardAutoClearSecs);
  const [advertiseAddr, setAdvertiseAddr] = useState(state.advertiseAddrs[0] ?? "");
  const [busy, setBusy] = useState(false);
  const [appVersion, setAppVersion] = useState("0.1.3");
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [installProgress, setInstallProgress] = useState<number | null>(null);

  useEffect(() => {
    void freeflowApi
      .getAppVersion()
      .then(setAppVersion)
      .catch(() => {});
  }, []);

  async function handleCheckUpdates() {
    setCheckingUpdate(true);
    try {
      const found = await freeflowApi.checkForUpdate();
      onUpdateFound(found);
      if (found) {
        onNotify(`Update v${found.version} ready to install`);
      } else {
        onNotify(`FreeFlow v${appVersion} is up to date`);
      }
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setCheckingUpdate(false);
    }
  }

  async function handleInstallUpdate() {
    if (!availableUpdate) return;
    setInstallProgress(0);
    try {
      await availableUpdate.installAndRelaunch((pct) => setInstallProgress(pct));
    } catch (err) {
      setInstallProgress(null);
      onNotify(String(err), true);
    }
  }

  async function handleSave() {
    setBusy(true);
    try {
      const next = await freeflowApi.updateSettings(autoClear, advertiseAddr);
      onUpdated(next);
      onNotify("Settings saved");
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  }

  async function handleSync() {
    setBusy(true);
    try {
      const next = await freeflowApi.syncNow();
      onUpdated(next);
      onNotify("Mesh synced");
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="p-3.5 space-y-3.5 overflow-y-auto h-full">
      <div className="p-3 rounded-xl bg-[#121215] border border-white/[0.08] space-y-2.5">
        <div className="text-xs font-semibold text-zinc-200">Clipboard Hygiene</div>
        <div className="grid grid-cols-4 gap-1.5">
          {[0, 30, 45, 60].map((secs) => (
            <button
              key={secs}
              type="button"
              onClick={() => setAutoClear(secs)}
              className={`py-1.5 rounded-md text-[11px] font-medium border transition ${
                autoClear === secs
                  ? "bg-emerald-500/15 border-emerald-500/40 text-emerald-300"
                  : "bg-[#09090B] border-white/[0.06] text-zinc-400"
              }`}
            >
              {secs === 0 ? "Off" : `${secs}s`}
            </button>
          ))}
        </div>
        <p className="text-[11px] text-zinc-400 leading-relaxed">
          Automatically wipes copied secrets from your OS clipboard and marks them hidden from
          Windows Win+V &amp; macOS pasteboard history.
        </p>
      </div>

      <div className="p-3 rounded-xl bg-[#121215] border border-white/[0.08] space-y-2">
        <label className="block text-xs font-semibold text-zinc-200">
          Advertised Tailscale Address
        </label>
        <input
          value={advertiseAddr}
          onChange={(e) => setAdvertiseAddr(e.target.value)}
          placeholder="100.x.y.z:4433"
          className="w-full px-2.5 py-1.5 rounded-lg bg-[#09090B] border border-white/[0.08] text-xs font-mono text-zinc-200 focus:outline-none focus:border-emerald-500/60"
        />
        <p className="text-[11px] text-zinc-400">
          Listening on <span className="font-mono text-zinc-300">{state.bindAddr}</span>
        </p>
      </div>

      <div className="flex gap-2">
        <button
          type="button"
          disabled={busy}
          onClick={handleSave}
          className="flex-1 flex items-center justify-center gap-1.5 py-2 rounded-lg bg-emerald-500 hover:bg-emerald-400 text-zinc-950 font-semibold text-xs transition"
        >
          <Save className="w-3.5 h-3.5" />
          Save Settings
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={handleSync}
          className="flex items-center justify-center gap-1.5 px-3 py-2 rounded-lg bg-[#18181D] hover:bg-[#222229] border border-white/[0.08] text-zinc-100 text-xs font-medium transition"
        >
          <RefreshCw className="w-3.5 h-3.5" />
          Sync Now
        </button>
      </div>

      {state.storage && (
        <div className="p-3 rounded-xl bg-[#121215]/70 border border-white/[0.06] space-y-1 text-[11px] text-zinc-400">
          <div className="font-semibold text-zinc-300 mb-1">Vault Storage</div>
          <div>
            Vault ID: <span className="font-mono text-zinc-300">{state.vaultId}</span>
          </div>
          <div>
            Items: {state.storage.activeItems} active / {state.storage.totalItems} total
          </div>
          <div>
            Chunks: {state.storage.localChunksCount} ({state.storage.localBlobBytes} bytes)
          </div>
          <div>Signed events: {state.storage.eventCount}</div>
        </div>
      )}

      <div className="p-3 rounded-xl bg-[#121215] border border-white/[0.08] space-y-2.5">
        <div className="flex items-center justify-between">
          <span className="text-xs font-semibold text-zinc-200">Updates</span>
          <span className="text-[11px] font-mono text-zinc-400 tabular-nums">v{appVersion}</span>
        </div>

        {availableUpdate ? (
          <div className="space-y-2">
            <button
              type="button"
              disabled={installProgress !== null}
              onClick={handleInstallUpdate}
              className="w-full flex items-center justify-center gap-1.5 py-2 rounded-lg bg-emerald-500 hover:bg-emerald-400 disabled:opacity-60 text-zinc-950 font-semibold text-xs transition tabular-nums"
            >
              <ArrowUpCircle className="w-3.5 h-3.5" />
              {installProgress !== null
                ? `Installing v${availableUpdate.version} (${installProgress}%)`
                : `Download & Relaunch v${availableUpdate.version}`}
            </button>
            {installProgress !== null && (
              <div className="h-1 rounded-full bg-zinc-800 overflow-hidden">
                <div
                  className="h-full bg-emerald-400 transition-all duration-200"
                  style={{ width: `${installProgress}%` }}
                />
              </div>
            )}
          </div>
        ) : (
          <button
            type="button"
            disabled={checkingUpdate}
            onClick={handleCheckUpdates}
            className="w-full flex items-center justify-center gap-1.5 py-1.5 rounded-lg bg-[#18181D] hover:bg-[#222229] border border-white/[0.08] text-zinc-200 text-xs font-medium transition"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${checkingUpdate ? "animate-spin text-emerald-400" : ""}`} />
            {checkingUpdate ? "Checking..." : "Check for Updates"}
          </button>
        )}
      </div>
    </div>
  );
}
