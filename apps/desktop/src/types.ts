export interface StorageStatsDto {
  totalItems: number;
  activeItems: number;
  burnedOrDeletedItems: number;
  localChunksCount: number;
  localBlobBytes: number;
  eventCount: number;
}

export interface PeerDto {
  deviceId: string;
  shortId: string;
  displayName: string;
  role: "Trusted" | "BlindReplica" | string;
  addrs: string[];
  addedAtUnix: number;
  revokedAtUnix: number | null;
  isSelf: boolean;
  online: boolean;
  lastSeenUnix: number | null;
}

export interface FeedItemDto {
  itemId: string;
  authorShortId: string;
  createdAtUnix: number;
  epoch: number;
  kind: "Text" | "File" | "Image" | "Video" | string;
  titleOrFilename: string;
  mimeType: string;
  textBody: string | null;
  thumbnailDataUrl: string | null;
  byteSize: number;
  expiresAtUnix: number | null;
  maxCopies: number | null;
  copyCount: number;
  availability:
    | "InlineOnly"
    | "Complete"
    | "Partial"
    | "RemoteOnly"
    | "Burned"
    | "Deleted"
    | string;
}

export interface AppStateDto {
  initialized: boolean;
  vaultId: string | null;
  deviceId: string | null;
  deviceName: string;
  role: string | null;
  currentEpoch: number;
  bindAddr: string;
  advertiseAddrs: string[];
  clipboardAutoClearSecs: number;
  defaultBurnTtlSecs: number;
  defaultBurnMaxCopies: number;
  connectedPeersCount: number;
  onlinePeerNames: string[];
  storage: StorageStatsDto | null;
  peers: PeerDto[];
  items: FeedItemDto[];
}

export interface InitVaultResultDto {
  recoveryKey: string;
  state: AppStateDto;
}

export interface PairResultDto {
  sasCode: string;
  state: AppStateDto;
}

export interface PairingOfferDto {
  qrSvg: string;
  offerJson: string;
  role: string;
  expiresAtUnix: number;
}

export interface CopyItemResultDto {
  copied: boolean;
  count: number;
  maxCopies: number | null;
  burnedNow: boolean;
  autoClearSecs: number;
}
