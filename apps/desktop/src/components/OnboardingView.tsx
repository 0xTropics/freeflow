import { useState } from "react";
import { Check, Copy, KeyRound, PlusCircle, QrCode } from "lucide-react";
import { freeflowApi } from "../api";
import type { AppStateDto } from "../types";
import { BrandMark } from "./BrandMark";

interface Props {
  initialDeviceName: string;
  initialBindAddr: string;
  initialAdvertiseAddr: string;
  pendingRecoveryKey: string | null;
  onRecoveryKeyCreated: (recoveryKey: string, state: AppStateDto) => void;
  onRecoveryConfirmed: () => void;
  onReady: (state: AppStateDto) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function OnboardingView({
  initialDeviceName,
  initialBindAddr,
  initialAdvertiseAddr,
  pendingRecoveryKey,
  onRecoveryKeyCreated,
  onRecoveryConfirmed,
  onReady,
  onNotify,
}: Props) {
  const [mode, setMode] = useState<"create" | "join">("create");
  const [deviceName, setDeviceName] = useState(initialDeviceName || "My Desktop");
  const [bindAddr, setBindAddr] = useState(initialBindAddr || "0.0.0.0:4433");
  const [advertiseAddr, setAdvertiseAddr] = useState(initialAdvertiseAddr);
  const [offerJson, setOfferJson] = useState("");
  const [busy, setBusy] = useState(false);

  const [ackRecovery, setAckRecovery] = useState(false);
  const [copiedKey, setCopiedKey] = useState(false);

  async function handleCreate() {
    setBusy(true);
    try {
      const res = await freeflowApi.initVault(
        deviceName,
        bindAddr,
        advertiseAddr || undefined,
      );
      setAckRecovery(false);
      setCopiedKey(false);
      onRecoveryKeyCreated(res.recoveryKey, res.state);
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

  async function handleCopyKey() {
    if (!pendingRecoveryKey) return;
    try {
      await navigator.clipboard.writeText(pendingRecoveryKey);
      setCopiedKey(true);
      onNotify("Recovery key copied to clipboard");
      window.setTimeout(() => setCopiedKey(false), 2500);
    } catch (err) {
      onNotify(String(err), true);
    }
  }

  if (pendingRecoveryKey) {
    return (
      <div className="p-5 space-y-4">
        <div className="flex items-center gap-2 text-emerald-400">
          <KeyRound className="w-5 h-5" />
          <h2 className="text-sm font-semibold tracking-tight">Save Your One-Time Recovery Key</h2>
        </div>
        <p className="text-xs text-zinc-400 leading-relaxed">
          FreeFlow is zero-knowledge E2EE. Save this checksummed recovery key in your password
          manager or offline backup. It cannot be displayed again once dismissed.
        </p>
        <div className="p-3 rounded-lg bg-[#121215] border border-emerald-500/35 font-mono text-xs text-emerald-300 break-all select-all">
          {pendingRecoveryKey}
        </div>
        <button
          type="button"
          onClick={handleCopyKey}
          className="w-full py-2 rounded-lg bg-[#141418] hover:bg-[#1C1C22] border border-white/[0.08] text-zinc-200 font-medium text-xs transition flex items-center justify-center gap-1.5"
        >
          {copiedKey ? (
            <>
              <Check className="w-3.5 h-3.5 text-emerald-400" />
              Copied to Clipboard
            </>
          ) : (
            <>
              <Copy className="w-3.5 h-3.5" />
              Copy Recovery Key
            </>
          )}
        </button>
        <label className="flex items-start gap-2.5 text-xs text-zinc-300 cursor-pointer">
          <input
            type="checkbox"
            checked={ackRecovery}
            onChange={(e) => setAckRecovery(e.target.checked)}
            className="mt-0.5 rounded border-zinc-700 bg-[#121215] text-emerald-500 focus:ring-emerald-500"
          />
          <span>I have safely stored this recovery key offline.</span>
        </label>
        <button
          disabled={!ackRecovery}
          onClick={onRecoveryConfirmed}
          className="w-full py-2.5 rounded-lg bg-emerald-500 hover:bg-emerald-400 disabled:opacity-35 text-zinc-950 font-semibold text-xs transition"
        >
          Open Encrypted Feed
        </button>
      </div>
    );
  }

  return (
    <div className="p-5 space-y-4">
      <div className="flex items-center gap-3">
        <BrandMark className="w-9 h-9 shrink-0" />
        <div>
          <h1 className="text-sm font-semibold text-zinc-100 tracking-tight">Welcome to FreeFlow</h1>
          <p className="text-[11px] text-zinc-400">Zero-cloud E2EE mesh over Tailscale</p>
        </div>
      </div>

      <div className="grid grid-cols-2 gap-1 p-1 rounded-lg bg-[#121215] border border-white/[0.07]">
        <button
          onClick={() => setMode("create")}
          className={`flex items-center justify-center gap-1.5 py-1.5 rounded-md text-xs font-medium transition ${
            mode === "create"
              ? "bg-[#1C1C22] text-zinc-100 shadow-sm border border-white/[0.06]"
              : "text-zinc-400 hover:text-zinc-200"
          }`}
        >
          <PlusCircle className="w-3.5 h-3.5" />
          New Vault
        </button>
        <button
          onClick={() => setMode("join")}
          className={`flex items-center justify-center gap-1.5 py-1.5 rounded-md text-xs font-medium transition ${
            mode === "join"
              ? "bg-[#1C1C22] text-zinc-100 shadow-sm border border-white/[0.06]"
              : "text-zinc-400 hover:text-zinc-200"
          }`}
        >
          <QrCode className="w-3.5 h-3.5" />
          Join Vault
        </button>
      </div>

      <div className="space-y-3">
        <div>
          <label className="block text-[11px] font-medium text-zinc-400 mb-1">
            Device Name
          </label>
          <input
            value={deviceName}
            onChange={(e) => setDeviceName(e.target.value)}
            placeholder="e.g. Workstation"
            className="w-full px-3 py-2 rounded-lg bg-[#121215] border border-white/[0.08] text-xs text-zinc-100 focus:outline-none focus:border-emerald-500/60"
          />
        </div>

        <div className="grid grid-cols-2 gap-2">
          <div>
            <label className="block text-[11px] font-medium text-zinc-400 mb-1">
              Bind Address
            </label>
            <input
              value={bindAddr}
              onChange={(e) => setBindAddr(e.target.value)}
              className="w-full px-2.5 py-1.5 rounded-lg bg-[#121215] border border-white/[0.08] text-[11px] font-mono text-zinc-200 focus:outline-none focus:border-emerald-500/60"
            />
          </div>
          <div>
            <label className="block text-[11px] font-medium text-zinc-400 mb-1">
              Tailscale Advertise Addr
            </label>
            <input
              value={advertiseAddr}
              onChange={(e) => setAdvertiseAddr(e.target.value)}
              placeholder="100.x.y.z:4433"
              className="w-full px-2.5 py-1.5 rounded-lg bg-[#121215] border border-white/[0.08] text-[11px] font-mono text-zinc-200 focus:outline-none focus:border-emerald-500/60"
            />
          </div>
        </div>

        {mode === "join" && (
          <div>
            <label className="block text-[11px] font-medium text-zinc-400 mb-1">
              Pairing Offer JSON
            </label>
            <textarea
              rows={4}
              value={offerJson}
              onChange={(e) => setOfferJson(e.target.value)}
              placeholder='{"version":1,"vault_id":...}'
              className="w-full px-3 py-2 rounded-lg bg-[#121215] border border-white/[0.08] text-[11px] font-mono text-zinc-200 focus:outline-none focus:border-emerald-500/60"
            />
          </div>
        )}

        <button
          disabled={busy}
          onClick={mode === "create" ? handleCreate : handleJoin}
          className="w-full py-2.5 rounded-lg bg-emerald-500 hover:bg-emerald-400 disabled:opacity-45 text-zinc-950 font-semibold text-xs transition"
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
