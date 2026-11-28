import { useState } from "react";
import {
  ClipboardCopy,
  Download,
  Eye,
  EyeOff,
  File as FileIcon,
  Flame,
  Image as ImageIcon,
  Lock,
  Paperclip,
  Send,
  Trash2,
  Upload,
  Video,
} from "lucide-react";
import { freeflowApi } from "../api";
import type { FeedItemDto } from "../types";

interface Props {
  items: FeedItemDto[];
  autoClearSecs: number;
  onRefresh: () => Promise<void>;
  onCopied: (autoClearSecs: number) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

function kindIcon(kind: string) {
  switch (kind) {
    case "Image":
      return <ImageIcon className="w-3.5 h-3.5 text-emerald-400 shrink-0" />;
    case "Video":
      return <Video className="w-3.5 h-3.5 text-sky-400 shrink-0" />;
    default:
      return <FileIcon className="w-3.5 h-3.5 text-amber-400 shrink-0" />;
  }
}

export function FeedView({
  items,
  autoClearSecs,
  onRefresh,
  onCopied,
  onNotify,
}: Props) {
  const [text, setText] = useState("");
  const [burnMode, setBurnMode] = useState(false);
  const [busy, setBusy] = useState(false);
  const [revealedIds, setRevealedIds] = useState<Record<string, boolean>>({});

  async function handleSendText() {
    if (!text.trim()) return;
    setBusy(true);
    try {
      await freeflowApi.postText(text, burnMode);
      setText("");
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  }

  async function handlePushClipboard() {
    setBusy(true);
    try {
      await freeflowApi.pushClipboard(burnMode);
      onNotify("Pushed clipboard to mesh");
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  }

  async function handleAttachFiles() {
    try {
      const paths = await freeflowApi.pickFiles();
      if (!paths.length) return;
      setBusy(true);
      for (const path of paths) {
        await freeflowApi.postFile(path, burnMode);
      }
      onNotify(`Encrypted & shared ${paths.length} file(s)`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  }

  async function handleCopy(item: FeedItemDto) {
    try {
      const res = await freeflowApi.copyItem(item.itemId);
      onCopied(res.autoClearSecs);
      const burnNote = res.burnedNow
        ? " · Burned (limit reached)"
        : res.maxCopies
          ? ` · copy ${res.count}/${res.maxCopies}`
          : "";
      if (burnNote) {
        onNotify(`Copied safely${burnNote}`);
      }
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  }

  async function handleDownload(item: FeedItemDto) {
    try {
      const dest = await freeflowApi.pickSavePath(item.titleOrFilename);
      if (!dest) return;
      await freeflowApi.downloadItem(item.itemId, dest);
      onNotify(`Saved to ${dest}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  }

  async function handleEvict(itemId: string) {
    try {
      await freeflowApi.evictLocalCache(itemId);
      onNotify("Local cache freed (still mirrored on Blind Replica)");
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  }

  async function handleDelete(itemId: string) {
    try {
      await freeflowApi.deleteItem(itemId);
      onNotify("Deleted across mesh");
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  }

  return (
    <div className="flex flex-col h-full">
      {/* Composer */}
      <div className="p-3 border-b border-white/[0.07] space-y-2 bg-[#0D0D10]">
        <textarea
          rows={2}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
              e.preventDefault();
              void handleSendText();
            }
          }}
          placeholder="Drop an API key, note, or drag & drop any file..."
          className="w-full px-3 py-2 rounded-lg bg-[#141418] border border-white/[0.08] text-xs text-zinc-100 placeholder:text-zinc-500 resize-none focus:outline-none focus:border-emerald-500/60"
        />

        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => setBurnMode((v) => !v)}
              className={`flex items-center gap-1 px-2 py-1 rounded-md text-[11px] font-medium border transition ${
                burnMode
                  ? "bg-amber-500/15 border-amber-500/40 text-amber-300"
                  : "bg-[#141418] border-white/[0.08] text-zinc-400 hover:text-zinc-200"
              }`}
              title="Toggle 1h TTL + Burn after 3 copies"
            >
              <Flame className="w-3 h-3" />
              {burnMode ? "Burn: 1h · 3x" : "Keep forever"}
            </button>

            <button
              type="button"
              onClick={handleAttachFiles}
              disabled={busy}
              className="p-1.5 rounded-md bg-[#141418] border border-white/[0.08] text-zinc-300 hover:text-white hover:border-white/20 transition"
              title="Attach file or media"
            >
              <Paperclip className="w-3.5 h-3.5" />
            </button>

            <button
              type="button"
              onClick={handlePushClipboard}
              disabled={busy}
              className="flex items-center gap-1 px-2 py-1 rounded-md bg-[#141418] border border-white/[0.08] text-[11px] text-zinc-300 hover:text-white hover:border-white/20 transition"
              title="Push current clipboard (Ctrl/Cmd+Shift+C)"
            >
              <Upload className="w-3 h-3" />
              Clip
            </button>
          </div>

          <button
            type="button"
            disabled={busy || !text.trim()}
            onClick={handleSendText}
            className="flex items-center gap-1 px-3 py-1 rounded-md bg-emerald-500 hover:bg-emerald-400 disabled:opacity-35 text-zinc-950 font-semibold text-xs transition"
          >
            <Send className="w-3 h-3" />
            Send
          </button>
        </div>
      </div>

      {/* Feed stream */}
      <div className="flex-1 overflow-y-auto p-3 space-y-2.5">
        {items.length === 0 ? (
          <div className="h-44 flex flex-col items-center justify-center text-center text-zinc-500 space-y-1.5">
            <Lock className="w-5 h-5 text-zinc-600" />
            <p className="text-xs font-medium text-zinc-300">Encrypted feed is empty</p>
            <p className="text-[11px] max-w-[260px] text-zinc-500">
              Press <span className="font-mono text-zinc-300">Ctrl+Shift+C</span> or drop a file
              anywhere here to sync across your mesh.
            </p>
          </div>
        ) : (
          items.map((item) => {
            const isText = item.kind === "Text";
            const isBurn = item.maxCopies !== null || item.expiresAtUnix !== null;
            const revealed = Boolean(revealedIds[item.itemId]);

            return (
              <div
                key={item.itemId}
                className="p-3 rounded-xl bg-[#121215] border border-white/[0.08] space-y-2.5 hover:border-white/[0.14] transition"
              >
                <div className="flex items-center justify-between gap-2 text-[11px] text-zinc-400">
                  <div className="flex items-center gap-1.5 min-w-0">
                    {isText ? (
                      <Lock className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                    ) : (
                      kindIcon(item.kind)
                    )}
                    <span className="truncate font-medium text-zinc-200">
                      {isText ? "Secret Snippet" : item.titleOrFilename}
                    </span>
                  </div>
                  <div className="flex items-center gap-1.5 shrink-0">
                    {isBurn && (
                      <span className="inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded bg-amber-500/15 border border-amber-500/25 text-amber-300 text-[10px] font-medium">
                        <Flame className="w-2.5 h-2.5" />
                        {item.maxCopies ? `${item.copyCount}/${item.maxCopies}` : "TTL"}
                      </span>
                    )}
                    <span className="font-mono text-[10px] text-zinc-500">
                      {item.authorShortId.slice(0, 6)}
                    </span>
                  </div>
                </div>

                {isText && item.textBody !== null ? (
                  <div className="relative group">
                    <div
                      onClick={() =>
                        setRevealedIds((prev) => ({
                          ...prev,
                          [item.itemId]: !prev[item.itemId],
                        }))
                      }
                      className={`px-2.5 py-2 pr-8 rounded-lg bg-[#09090B] border border-white/[0.06] font-mono text-[11px] break-all cursor-pointer select-none transition ${
                        isBurn && !revealed
                          ? "blur-sm hover:blur-[2px] text-zinc-300"
                          : "text-zinc-200"
                      }`}
                      title={isBurn ? "Click to reveal / hide" : undefined}
                    >
                      {item.textBody}
                    </div>
                    {isBurn && (
                      <button
                        type="button"
                        onClick={() =>
                          setRevealedIds((prev) => ({
                            ...prev,
                            [item.itemId]: !prev[item.itemId],
                          }))
                        }
                        className="absolute right-2 top-2 text-zinc-500 hover:text-zinc-300"
                        title={revealed ? "Hide secret" : "Reveal secret"}
                      >
                        {revealed ? (
                          <EyeOff className="w-3.5 h-3.5" />
                        ) : (
                          <Eye className="w-3.5 h-3.5" />
                        )}
                      </button>
                    )}
                  </div>
                ) : (
                  <div className="space-y-2">
                    {item.thumbnailDataUrl && (
                      <div className="relative rounded-lg overflow-hidden border border-white/[0.08] bg-[#09090B]">
                        <img
                          src={item.thumbnailDataUrl}
                          alt={item.titleOrFilename}
                          className="w-full max-h-40 object-cover"
                        />
                        <span className="absolute bottom-1.5 right-1.5 px-1.5 py-0.5 rounded bg-black/70 backdrop-blur text-[10px] font-mono text-zinc-200 border border-white/10">
                          E2EE Preview
                        </span>
                      </div>
                    )}
                    <div className="flex items-center justify-between text-[11px] text-zinc-400 px-0.5">
                      <span className="font-mono">{formatBytes(item.byteSize)}</span>
                      <span
                        className={`px-1.5 py-0.5 rounded text-[10px] font-medium border ${
                          item.availability === "Complete"
                            ? "bg-emerald-500/10 border-emerald-500/25 text-emerald-300"
                            : "bg-zinc-800/80 border-white/[0.08] text-zinc-300"
                        }`}
                      >
                        {item.availability === "Complete" ? "Cached locally" : item.availability}
                      </span>
                    </div>
                  </div>
                )}

                <div className="flex items-center justify-between pt-0.5">
                  {isText ? (
                    <button
                      type="button"
                      onClick={() => handleCopy(item)}
                      className="flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-emerald-500/15 hover:bg-emerald-500/25 border border-emerald-500/30 text-emerald-300 text-[11px] font-medium transition"
                    >
                      <ClipboardCopy className="w-3 h-3" />
                      Copy{autoClearSecs > 0 ? ` · ${autoClearSecs}s` : ""}
                    </button>
                  ) : (
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => handleDownload(item)}
                        className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-sky-500/15 hover:bg-sky-500/25 border border-sky-500/30 text-sky-300 text-[11px] font-medium transition"
                      >
                        <Download className="w-3 h-3" />
                        Save
                      </button>
                      {item.availability === "Complete" && (
                        <button
                          type="button"
                          onClick={() => handleEvict(item.itemId)}
                          className="px-2 py-1 rounded-md bg-zinc-800/80 hover:bg-zinc-700 border border-white/[0.06] text-zinc-300 text-[11px] transition"
                          title="Free local disk cache while keeping on Blind Replica"
                        >
                          Evict
                        </button>
                      )}
                    </div>
                  )}

                  <button
                    type="button"
                    onClick={() => handleDelete(item.itemId)}
                    className="p-1.5 rounded-md text-zinc-500 hover:text-rose-400 hover:bg-rose-500/10 transition"
                    title="Delete across all peers"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
