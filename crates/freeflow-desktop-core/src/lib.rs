pub mod clipboard;
pub mod config;
pub mod controller;
pub mod dto;
pub mod error;

pub use clipboard::{ClipboardBackend, ClipboardCoordinator};
pub use config::{DesktopConfig, detect_tailscale_ipv4};
pub use controller::DesktopController;
pub use dto::{
    AppStateDto, CopyItemResultDto, FeedItemDto, InitVaultResultDto, PairResultDto,
    PairingOfferDto, PeerDto, StorageStatsDto,
};
pub use error::DesktopError;
