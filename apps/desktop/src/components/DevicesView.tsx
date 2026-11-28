import { useState } from "react";
import { Copy, QrCode, Server, ShieldAlert, Smartphone } from "lucide-react";
import { freeflowApi } from "../api";
import type { PairingOfferDto, PeerDto } from "../types";

interface Props {
  peers: PeerDto[];
  currentEpoch: number;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function DevicesView({ peers, currentEpoch, onRefresh, onNotify }: Props) {
  const [role, setRole] = useState<"trusted_peer" | "blind_replica">("trusted_peer");
  const [offer, setOffer] = useState<PairingOfferDto | null>(null);
  const [busy, setBusy] = useState(false);

  async function handleGenerateOffer() {
    setBusy(true);
    try {
      const res = await freeflowApi.createPairingOffer(role, 300);
      setOffer(res);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  }

  async function handleRevoke(peer: PeerDto) {
    try {
      await freeflowApi.revokeDevice(peer.deviceId);
      onNotify(`Revoked ${peer.displayName} & rotated vault epoch`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  }

  async function copyOfferJson() {
    if (!offer) return;
    await navigator.clipboard.writeText(offer.offerJson);
    onNotify("Copied pairing offer JSON");
  }

  return (
    <div className="p-3.5 space-y-4 overflow-y-auto h-full">
      <div className="flex items-center justify-between">
        <h2 className="text-xs font-semibold text-slate-200 uppercase tracking-wider">
          Mesh Devices ({peers.filter((p) => !p.revokedAtUnix).length} active)
        </h2>
        <span className="px-2 py-0.5 rounded bg-slate-800 text-[10px] font-mono text-slate-300">
          Epoch {currentEpoch}
        </span>
      </div>

      <div className="space-y-2">
        {peers.map((peer) => {
          const revoked = peer.revokedAtUnix !== null;
          return (
            <div
              key={peer.deviceId}
              className={`p-2.5 rounded-lg border flex items-center justify-between gap-2 ${
                revoked
                  ? "bg-slate-950 border-slate-800/60 opacity-50"
                  : "bg-slate-900 border-slate-800"
              }`}
            >
              <div className="min-w-0 space-y-0.5">
                <div className="flex items-center gap-1.5">
                  {peer.role === "BlindReplica" ? (
                    <Server className="w-3.5 h-3.5 text-violet-400 shrink-0" />
                  ) : (
                    <Smartphone className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                  )}
                  <span className="text-xs font-medium text-slate-100 truncate">
                    {peer.displayName}
                  </span>
                  {peer.isSelf && (
                    <span className="px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 text-[10px]">
                      This device
                    </span>
                  )}
                </div>
                <div className="text-[10px] font-mono text-slate-400 truncate">
                  {peer.role} · {peer.shortId} · {peer.addrs[0] ?? "no addr"}
                </div>
              </div>

              {!peer.isSelf && !revoked && (
                <button
                  type="button"
                  onClick={() => handleRevoke(peer)}
                  className="flex items-center gap-1 px-2 py-1 rounded bg-rose-500/10 hover:bg-rose-500/20 border border-rose-500/30 text-rose-300 text-[11px] shrink-0 transition"
                >
                  <ShieldAlert className="w-3 h-3" />
                  Revoke
                </button>
              )}
              {revoked && (
                <span className="text-[10px] text-rose-400 font-medium">Revoked</span>
              )}
            </div>
          );
        })}
      </div>

      <div className="p-3 rounded-xl bg-slate-900/70 border border-slate-800 space-y-3">
        <div className="flex items-center gap-1.5 text-xs font-semibold text-slate-200">
          <QrCode className="w-4 h-4 text-emerald-400" />
          Pair New Device
        </div>

        <div className="grid grid-cols-2 gap-1.5">
          <button
            type="button"
            onClick={() => setRole("trusted_peer")}
            className={`py-1.5 rounded-md text-[11px] font-medium border transition ${
              role === "trusted_peer"
                ? "bg-emerald-500/15 border-emerald-500/40 text-emerald-300"
                : "bg-slate-950 border-slate-800 text-slate-400"
            }`}
          >
            Trusted Device
          </button>
          <button
            type="button"
            onClick={() => setRole("blind_replica")}
            className={`py-1.5 rounded-md text-[11px] font-medium border transition ${
              role === "blind_replica"
                ? "bg-violet-500/15 border-violet-500/40 text-violet-300"
                : "bg-slate-950 border-slate-800 text-slate-400"
            }`}
          >
            Blind Replica
          </button>
        </div>

        <button
          type="button"
          disabled={busy}
          onClick={handleGenerateOffer}
          className="w-full py-2 rounded-lg bg-slate-800 hover:bg-slate-700 text-slate-100 text-xs font-medium transition"
        >
          {busy ? "Generating..." : "Generate QR Pairing Offer (5m)"}
        </button>

        {offer && (
          <div className="space-y-2 pt-1">
            <div
              className="mx-auto w-[190px] h-[190px] p-2 rounded-lg bg-white flex items-center justify-center [&>svg]:w-full [&>svg]:h-full"
              dangerouslySetInnerHTML={{ __html: offer.qrSvg }}
            />
            <button
              type="button"
              onClick={copyOfferJson}
              className="w-full flex items-center justify-center gap-1.5 py-1.5 rounded-lg bg-slate-950 border border-slate-800 hover:border-slate-700 text-[11px] text-slate-300 transition"
            >
              <Copy className="w-3 h-3" />
              Copy JSON Offer (for freeflowd / CLI)
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
