//! Help ▸ Check for updates and the check at start.
//!
//! Atlas fork: through Atlas PDF's own flow (`atlas::updates`), not craft-update's `Updater`,
//! which installs PdfCraft's releases. The desktop app supplies the release source and, for the
//! copies its Setup installed, the updater; this file keeps the calls the rest of the app makes.

// Atlas fork: Atlas PDF's release source and updater (`atlas::updates`).
#[cfg(not(target_arch = "wasm32"))]
pub use crate::atlas::updates::{Release, UpdateSource, Updater, is_newer};

use crate::PdfCraftApp;

/// Where every release is listed. Atlas fork: Atlas PDF's releases, never PdfCraft's.
pub const RELEASES_PAGE: &str = "https://github.com/jp117/atlas-pdf/releases";

impl PdfCraftApp {
    /// Help ▸ Check for updates: ask for the latest release and show the outcome in a dialog.
    pub fn check_for_updates(&mut self) {
        // Atlas fork: Atlas PDF's update check.
        #[cfg(not(target_arch = "wasm32"))]
        crate::atlas::updates::check_for_updates(self);
        #[cfg(target_arch = "wasm32")]
        self.open_url(RELEASES_PAGE);
    }

    /// One frame of the update flow, before the dialog host runs: the check at start, the
    /// finished checks and downloads, and the dialog's answer.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn update_logic(&mut self, ctx: &egui::Context) {
        // Atlas fork: Atlas PDF's update flow.
        crate::atlas::updates::logic(self, ctx);
    }
}
