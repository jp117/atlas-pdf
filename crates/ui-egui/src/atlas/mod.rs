//! Atlas fork: what Atlas PDF adds to the window.
//!
//! Everything Atlas adds lives here, reached from a handful of one-line hooks in the upstream
//! files, so the fork merges cleanly. Strings are plain English on purpose: `tl!` literals would
//! have to be added to every upstream translation catalogue.
//!
//! Only the updater is wired in so far. The takeoff tool and panel, the Layers panel, the printer
//! rules, page drops and torn-off tabs (`takeoff_*`, `layers_panel`, `print_*`, `printer_papers`,
//! `page_drop`, `tear_off`) come back with their ports onto PdfCraft 0.23.2, each adding its
//! module and its state below.

pub(crate) mod updates;

/// Atlas's per-window state.
#[derive(Default)]
pub(crate) struct AtlasState {
    /// The update check, and an installed copy's updater.
    pub(crate) updates: updates::UpdateState,
}
