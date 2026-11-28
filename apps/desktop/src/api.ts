import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { relaunch } from "@tauri-apps/plugin-process";
import { check } from "@tauri-apps/plugin-updater";
import type {
  AppStateDto,
  CopyItemResultDto,
  FeedItemDto,
  InitVaultResultDto,
  PairingOfferDto,
  PairResultDto,
} from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

const mockState: AppStateDto = {
  initialized: false,
  vaultId: null,
  deviceId: null,
  deviceName: "FreeFlow Preview",
  role: null,
  currentEpoch: 0,
  bindAddr: "0.0.0.0:4433",
  advertiseAddrs: ["100.64.0.10:4433"],
  clipboardAutoClearSecs: 45,
  defaultBurnTtlSecs: 3600,
  defaultBurnMaxCopies: 3,
  connectedPeersCount: 0,
  onlinePeerNames: [],
  storage: null,
  peers: [],
  items: [],
};

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauriRuntime()) {
    throw new Error(`Tauri command '${cmd}' unavailable in browser preview`);
  }
  return invoke<T>(cmd, args);
}

export const freeflowApi = {
  async getState(): Promise<AppStateDto> {
    if (!isTauriRuntime()) return mockState;
    return call("get_state");
  },
  initVault(
    deviceName: string,
    bindAddr?: string,
    advertiseAddr?: string,
  ): Promise<InitVaultResultDto> {
    return call("init_vault", { deviceName, bindAddr, advertiseAddr });
  },
  pairWithOffer(
    deviceName: string,
    offerJson: string,
    bindAddr?: string,
    advertiseAddr?: string,
  ): Promise<PairResultDto> {
    return call("pair_with_offer", {
      deviceName,
      offerJson,
      bindAddr,
      advertiseAddr,
    });
  },
  createPairingOffer(role: string, ttlSecs?: number): Promise<PairingOfferDto> {
    return call("create_pairing_offer", { role, ttlSecs });
  },
  postText(text: string, burnMode: boolean): Promise<FeedItemDto> {
    return call("post_text", { text, burnMode });
  },
  pushClipboard(burnMode: boolean): Promise<FeedItemDto> {
    return call("push_clipboard", { burnMode });
  },
  postFile(path: string, burnMode: boolean): Promise<FeedItemDto> {
    return call("post_file", { path, burnMode });
  },
  copyItem(itemId: string): Promise<CopyItemResultDto> {
    return call("copy_item", { itemId });
  },
  downloadItem(itemId: string, destPath: string): Promise<string> {
    return call("download_item", { itemId, destPath });
  },
  evictLocalCache(itemId: string): Promise<void> {
    return call("evict_local_cache", { itemId });
  },
  deleteItem(itemId: string): Promise<void> {
    return call("delete_item", { itemId });
  },
  revokeDevice(deviceId: string): Promise<void> {
    return call("revoke_device", { deviceId });
  },
  syncNow(): Promise<AppStateDto> {
    return call("sync_now");
  },
  updateSettings(
    clipboardAutoClearSecs: number,
    advertiseAddr?: string,
  ): Promise<AppStateDto> {
    return call("update_settings", {
      clipboardAutoClearSecs,
      advertiseAddr: advertiseAddr || null,
    });
  },
  clearClipboardNow(): Promise<void> {
    return call("clear_clipboard_now");
  },
  async pickFiles(): Promise<string[]> {
    if (!isTauriRuntime()) return [];
    const selected = await openDialog({ multiple: true });
    if (!selected) return [];
    return Array.isArray(selected) ? selected : [selected];
  },
  async pickSavePath(defaultName: string): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    return saveDialog({ defaultPath: defaultName });
  },
  async onMeshUpdated(cb: () => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen("freeflow://updated", () => cb());
  },
  async onFileDrop(cb: (paths: string[]) => void): Promise<UnlistenFn> {
    if (!isTauriRuntime()) return () => {};
    return listen<{ paths: string[] }>("tauri://drag-drop", (event) => {
      if (event.payload?.paths?.length) {
        cb(event.payload.paths);
      }
    });
  },
  async getAppVersion(): Promise<string> {
    if (!isTauriRuntime()) return "0.1.3";
    return getVersion();
  },
  async checkForUpdate(): Promise<AvailableUpdate | null> {
    if (!isTauriRuntime()) return null;
    const update = await check();
    if (!update) return null;
    return {
      version: update.version,
      body: update.body ?? null,
      async installAndRelaunch(onProgress?: (pct: number) => void) {
        let downloaded = 0;
        let contentLength = 0;
        await update.downloadAndInstall((event) => {
          if (event.event === "Started") {
            contentLength = event.data.contentLength ?? 0;
          } else if (event.event === "Progress") {
            downloaded += event.data.chunkLength;
            if (contentLength > 0 && onProgress) {
              onProgress(Math.min(100, Math.round((downloaded / contentLength) * 100)));
            }
          } else if (event.event === "Finished" && onProgress) {
            onProgress(100);
          }
        });
        await relaunch();
      },
    };
  },
};

export interface AvailableUpdate {
  version: string;
  body: string | null;
  installAndRelaunch: (onProgress?: (pct: number) => void) => Promise<void>;
}
