import { useState } from "react";
import { RefreshCw, Save } from "lucide-react";
import { freeflowApi } from "../api";
import type { AppStateDto } from "../types";

interface Props {
  state: AppStateDto;
  onUpdated: (next: AppStateDto) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function SettingsView({ state, onUpdated, onNotify }: Props) {
  const [autoClear, setAutoClear] = useState(state.clipboardAutoClearSecs);
  const [advertiseAddr, setAdvertiseAddr] = useState(state.advertiseAddrs[0] ?? "");
  const [busy, setBusy] = useState(false);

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
    </div>
  );
}
