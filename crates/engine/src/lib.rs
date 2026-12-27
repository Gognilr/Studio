//! Managed runtime manifest verification, process runner, PPTX deck snapshot,
//! speaker authorization, and hierarchical cache keying (ZK-09, ZK-10, ZK-11, ZK-21).

mod audition_cache;
pub mod cache;
pub mod deck;
pub mod registry;
pub mod runner;
mod runtime_inventory;
pub mod speaker;
pub mod voice;

pub use cache::{CacheKeyInput, HierarchicalCache};
pub use deck::{
    inspect_png_fallback, parse_pptx_bytes, snapshot_pptx, DeckError, DeckInventory, DeckSnapshot,
    FallbackPngReport, ParsedDeckResult, ParsedSlide, SlideAspect, SlideFallbackItem,
};
pub use registry::{ManifestEntry, RegistryError, RuntimeManifest, RuntimeRegistry};
pub use runner::{
    run_managed_command, ManagedCommand, ProcessLock, RunnerError, RunnerOptions, RunnerResult,
};
pub use speaker::{
    LegacySpeakerInput, SpeakerAuthorizationError, SpeakerRegistry, VerifiedSpeakerProfile,
};
