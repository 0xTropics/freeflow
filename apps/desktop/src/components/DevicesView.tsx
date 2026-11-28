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

function formatLastSeen(lastSeenUnix: number | null): string {
  if (!lastSeenUnix) return "Never connected";
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - lastSeenUnix);
  if (diff < 60) return "Seen just now";
  if (diff < 3600) return `Seen ${Math.floor(diff / 60)}m ago`;
  return `Seen ${Math.floor(diff / 3600)}h ago`;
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
        <h2 className="text-[11px] font-semibold text-zinc-400 uppercase tracking-wider">
          Mesh Devices ({peers.filter((p) => !p.revokedAtUnix).length} active)
        </h2>
        <span className="px-2 py-0.5 rounded bg-[#141418] border border-white/[0.08] text-[10px] font-mono text-zinc-300">
          Epoch {currentEpoch}
        </span>
      </div>

      <div className="space-y-2">
        {peers.map((peer) => {
          const revoked = peer.revokedAtUnix !== null;
          return (
            <div
              key={peer.deviceId}
              className={`p-2.5 rounded-xl border flex items-center justify-between gap-2 ${
                revoked
                  ? "bg-[#09090B] border-white/[0.04] opacity-45"
                  : "bg-[#121215] border-white/[0.08]"
              }`}
            >
              <div className="min-w-0 space-y-0.5">
                <div className="flex items-center gap-1.5">
                  <span
                    className={`w-2 h-2 rounded-full shrink-0 ${
                      revoked
                        ? "bg-rose-500"
                        : peer.isSelf || peer.online
                          ? "bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.7)]"
                          : "bg-zinc-600"
                    }`}
                  />
                  {peer.role === "BlindReplica" ? (
                    <Server className="w-3.5 h-3.5 text-violet-400 shrink-0" />
                  ) : (
                    <Smartphone className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                  )}
                  <span className="text-xs font-medium text-zinc-100 truncate">
                    {peer.displayName}
                  </span>
                  {peer.isSelf && (
                    <span className="px-1.5 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/25 text-emerald-300 text-[10px]">
                      This device
                    </span>
                  )}
                </div>
                <div className="text-[10px] font-mono text-zinc-400 truncate pl-3.5">
                  {peer.role} · {peer.isSelf ? "Online" : peer.online ? "Online now" : formatLastSeen(peer.lastSeenUnix)} · {peer.addrs[0] ?? "no addr"}
                </div>
              </div>

              {!peer.isSelf && !revoked && (
                <button
                  type="button"
                  onClick={() => handleRevoke(peer)}
                  className="flex items-center gap-1 px-2 py-1 rounded-md bg-rose-500/10 hover:bg-rose-500/20 border border-rose-500/30 text-rose-300 text-[11px] shrink-0 transition"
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

      <div className="p-3 rounded-xl bg-[#121215] border border-white/[0.08] space-y-3">
        <div className="flex items-center gap-1.5 text-xs font-semibold text-zinc-200">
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
                : "bg-[#09090B] border-white/[0.06] text-zinc-400"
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
                : "bg-[#09090B] border-white/[0.06] text-zinc-400"
            }`}
          >
            Blind Replica
          </button>
        </div>

        <button
          type="button"
          disabled={busy}
          onClick={handleGenerateOffer}
          className="w-full py-2 rounded-lg bg-[#1C1C22] hover:bg-[#25252D] border border-white/[0.08] text-zinc-100 text-xs font-medium transition"
        >
          {busy ? "Generating..." : "Generate QR Pairing Offer (5m)"}
        </button>

        {offer && (
          <div className="space-y-2 pt-1">
            <div
              className="mx-auto w-[190px] h-[190px] p-2 rounded-xl bg-white flex items-center justify-center [&>svg]:w-full [&>svg]:h-full"
              dangerouslySetInnerHTML={{ __html: offer.qrSvg }}
            />
            <button
              type="button"
              onClick={copyOfferJson}
              className="w-full flex items-center justify-center gap-1.5 py-1.5 rounded-lg bg-[#09090B] border border-white/[0.08] hover:border-white/20 text-[11px] text-zinc-300 transition"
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
