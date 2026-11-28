import { useState } from "react";
import { KeyRound, PlusCircle, QrCode, ShieldCheck } from "lucide-react";
import { freeflowApi } from "../api";
import type { AppStateDto } from "../types";

interface Props {
  initialDeviceName: string;
  initialBindAddr: string;
  initialAdvertiseAddr: string;
  onReady: (state: AppStateDto) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function OnboardingView({
  initialDeviceName,
  initialBindAddr,
  initialAdvertiseAddr,
  onReady,
  onNotify,
}: Props) {
  const [mode, setMode] = useState<"create" | "join">("create");
  const [deviceName, setDeviceName] = useState(initialDeviceName || "My Desktop");
  const [bindAddr, setBindAddr] = useState(initialBindAddr || "0.0.0.0:4433");
  const [advertiseAddr, setAdvertiseAddr] = useState(initialAdvertiseAddr);
  const [offerJson, setOfferJson] = useState("");
  const [busy, setBusy] = useState(false);

  const [recoveryKey, setRecoveryKey] = useState<string | null>(null);
  const [pendingState, setPendingState] = useState<AppStateDto | null>(null);
  const [ackRecovery, setAckRecovery] = useState(false);

  async function handleCreate() {
    setBusy(true);
    try {
      const res = await freeflowApi.initVault(
        deviceName,
        bindAddr,
        advertiseAddr || undefined,
      );
      setRecoveryKey(res.recoveryKey);
      setPendingState(res.state);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  }

  async function handleJoin() {
    if (!offerJson.trim()) {
      onNotify("Paste a pairing offer JSON payload first.", true);
      return;
    }
    setBusy(true);
    try {
      const res = await freeflowApi.pairWithOffer(
        deviceName,
        offerJson,
        bindAddr,
        advertiseAddr || undefined,
      );
      onNotify(`Paired! Verify SAS code: ${res.sasCode}`);
      onReady(res.state);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  }

  if (recoveryKey && pendingState) {
    return (
      <div className="p-5 space-y-4">
        <div className="flex items-center gap-2 text-emerald-400">
          <KeyRound className="w-5 h-5" />
          <h2 className="text-base font-semibold">Save Your One-Time Recovery Key</h2>
        </div>
        <p className="text-xs text-slate-300 leading-relaxed">
          FreeFlow is zero-knowledge E2EE. Print or store this checksummed recovery key offline.
          It will not be shown again.
        </p>
        <div className="p-3 rounded-lg bg-slate-900 border border-emerald-500/40 font-mono text-xs text-emerald-300 break-all select-all">
          {recoveryKey}
        </div>
        <label className="flex items-start gap-2.5 text-xs text-slate-300 cursor-pointer">
          <input
            type="checkbox"
            checked={ackRecovery}
            onChange={(e) => setAckRecovery(e.target.checked)}
            className="mt-0.5 rounded border-slate-700 bg-slate-900 text-emerald-500 focus:ring-emerald-500"
          />
          <span>I have safely stored this recovery key offline.</span>
        </label>
        <button
          disabled={!ackRecovery}
          onClick={() => onReady(pendingState)}
          className="w-full py-2.5 rounded-lg bg-emerald-500 hover:bg-emerald-400 disabled:opacity-40 text-slate-950 font-semibold text-sm transition"
        >
          Open Encrypted Feed
        </button>
      </div>
    );
  }

  return (
    <div className="p-5 space-y-4">
      <div className="flex items-center gap-2.5">
        <div className="w-8 h-8 rounded-lg bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400">
          <ShieldCheck className="w-4 h-4" />
        </div>
        <div>
          <h1 className="text-sm font-semibold text-slate-100">Welcome to FreeFlow</h1>
          <p className="text-[11px] text-slate-400">Zero-cloud E2EE mesh over Tailscale</p>
        </div>
      </div>

      <div className="grid grid-cols-2 gap-1.5 p-1 rounded-lg bg-slate-900 border border-slate-800">
        <button
          onClick={() => setMode("create")}
          className={`flex items-center justify-center gap-1.5 py-1.5 rounded-md text-xs font-medium transition ${
            mode === "create"
              ? "bg-slate-800 text-slate-100 shadow-sm"
              : "text-slate-400 hover:text-slate-200"
          }`}
        >
          <PlusCircle className="w-3.5 h-3.5" />
          New Vault
        </button>
        <button
          onClick={() => setMode("join")}
          className={`flex items-center justify-center gap-1.5 py-1.5 rounded-md text-xs font-medium transition ${
            mode === "join"
              ? "bg-slate-800 text-slate-100 shadow-sm"
              : "text-slate-400 hover:text-slate-200"
          }`}
        >
          <QrCode className="w-3.5 h-3.5" />
          Join Vault
        </button>
      </div>

      <div className="space-y-3">
        <div>
          <label className="block text-[11px] font-medium text-slate-400 mb-1">
            Device Name
          </label>
          <input
            value={deviceName}
            onChange={(e) => setDeviceName(e.target.value)}
            placeholder="e.g. Windows PC"
            className="w-full px-3 py-2 rounded-lg bg-slate-900 border border-slate-800 text-xs text-slate-100 focus:outline-none focus:border-emerald-500"
          />
        </div>

        <div className="grid grid-cols-2 gap-2">
          <div>
            <label className="block text-[11px] font-medium text-slate-400 mb-1">
              Bind Address
            </label>
            <input
              value={bindAddr}
              onChange={(e) => setBindAddr(e.target.value)}
              className="w-full px-2.5 py-1.5 rounded-lg bg-slate-900 border border-slate-800 text-[11px] font-mono text-slate-200 focus:outline-none focus:border-emerald-500"
            />
          </div>
          <div>
            <label className="block text-[11px] font-medium text-slate-400 mb-1">
              Tailscale Advertise Addr
            </label>
            <input
              value={advertiseAddr}
              onChange={(e) => setAdvertiseAddr(e.target.value)}
              placeholder="100.x.y.z:4433"
              className="w-full px-2.5 py-1.5 rounded-lg bg-slate-900 border border-slate-800 text-[11px] font-mono text-slate-200 focus:outline-none focus:border-emerald-500"
            />
          </div>
        </div>

        {mode === "join" && (
          <div>
            <label className="block text-[11px] font-medium text-slate-400 mb-1">
              Pairing Offer JSON
            </label>
            <textarea
              rows={4}
              value={offerJson}
              onChange={(e) => setOfferJson(e.target.value)}
              placeholder='{"version":1,"vault_id":...}'
              className="w-full px-3 py-2 rounded-lg bg-slate-900 border border-slate-800 text-[11px] font-mono text-slate-200 focus:outline-none focus:border-emerald-500"
            />
          </div>
        )}

        <button
          disabled={busy}
          onClick={mode === "create" ? handleCreate : handleJoin}
          className="w-full py-2.5 rounded-lg bg-emerald-500 hover:bg-emerald-400 disabled:opacity-50 text-slate-950 font-semibold text-xs transition"
        >
          {busy
            ? "Working..."
            : mode === "create"
              ? "Create Encrypted Vault"
              : "Pair With Vault"}
        </button>
      </div>
    </div>
  );
}
