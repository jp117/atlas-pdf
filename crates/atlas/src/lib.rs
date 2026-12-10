//! pdfcraft-atlas — Atlas Switch's construction-drawing logic (L4).
//!
//! The rules the Atlas fork layers on top of PdfCraft, kept out of the upstream crates so the
//! fork stays easy to rebase:
//! - [`layers`]: group CAD layer names (NCS discipline designators, xref prefixes, per-page
//!   containers from combined files) and turn panel actions into layer visibility changes.
//!   Pure logic.
//! - [`drawing_compare`]: compare two issues of a drawing set, sheet by sheet, and build an
//!   overlay of them with the changes marked.
//! - [`brand`]: the app's name, the name of its per-user folders and its Linux desktop id.
//! - [`desktop_entry`]: the launcher entry the Linux AppImage writes for itself.
//! - [`print_rules`]: which printer and paper a document's pages belong on.
//! - [`printer_papers`]: which papers a printer's driver takes.
//! - [`takeoff`]: takeoff marks (included / included with comments / excluded) stored as
//!   standard Square annotations with a private `/AtlasTakeoff` dictionary.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod brand;
pub mod desktop_entry;
pub mod drawing_compare;
pub mod layers;
pub mod print_rules;
pub mod printer_papers;
pub mod takeoff;
