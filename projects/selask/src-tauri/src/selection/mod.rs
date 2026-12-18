//! @brief Windows global text selection detection and capture subsystem.

pub mod clipboard;
pub mod filter;
pub mod hook;
pub mod uia;
pub mod worker;

use std::sync::mpsc::sync_channel;
use std::sync::Arc;

use hook::{HookHandle, HOOK_CHANNEL_CAPACITY};
use worker::{spawn_worker, SelectionHost};

/// @brief Start the global input hook thread and its dedicated selection worker thread.
pub fn start_selection_service(host: Arc<dyn SelectionHost>) -> HookHandle {
    let (tx, rx) = sync_channel(HOOK_CHANNEL_CAPACITY);
    spawn_worker(rx, host);
    HookHandle::start(tx)
}
