//! Atlas fork: the Print dialog following the printer rules, in the real shell. Printers here are
//! names in a list: no job reaches a spooler, and `packaging/windows/test-print-hold.ps1` covers
//! the real drivers through the real window.
//!
//! The dialog is the hosted `HostedPrint`, driven as automation drives it (`ui.dialog.set` on its
//! rows, its action ids, its OK) on a host whose jobs the test runs (`crate::print::Rig`). The
//! rules' own rows are `atlas.*`.

use std::sync::{Arc, Mutex};

use craft::host::ScriptedFiles;
use craft::print::ui::Destination;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use pdfcraft_atlas::print_rules::{PrinterRule, PrinterRules, paper_named};
use pdfcraft_atlas::printer_papers::DriverPapers;
use pdfcraft_engine::print::{SizeMode, spool};
use pdfcraft_ui_egui::{PdfCraftApp, PrintHandling};
use serde_json::json;

use crate::print::{Rig, printer, restore, rig_on};

const CANON_C: &str = "Canon TX-3200 18x24";
const CANON_D: &str = "Canon TX-3200";
const OFFICE: &str = "HP LaserJet M607 [F35101]";

const ARCH_C: (u32, u32) = (1296, 1728);
const ARCH_D: (u32, u32) = (1728, 2592);
const LETTER: (u32, u32) = (612, 792);

/// A document of these page sizes.
fn drawing(pages: &[(u32, u32)]) -> Vec<u8> {
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", i + 3)).collect();
    let mut objects =
        vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string(), format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len())];
    for (w, h) in pages {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] >>"));
    }
    let mut bytes = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(bytes.len());
        bytes.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", i + 1).as_bytes());
    }
    let xref = bytes.len();
    bytes.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in offsets {
        bytes.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    bytes.extend_from_slice(format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    bytes
}

const ALL: &[&str] = &[OFFICE, CANON_D, CANON_C];

/// The app with these printers installed (the office printer the default) and this document open,
/// prepared by `setup` first. The drivers say nothing of their papers, so nothing asks CUPS.
fn rig_with(pages: &[(u32, u32)], installed: &'static [&'static str], setup: impl FnOnce(&mut PdfCraftApp) + 'static) -> Rig {
    let bytes = drawing(pages);
    rig_on(ScriptedFiles::new(), move |app| {
        setup(app);
        app.printer_source = Some(Arc::new(move || installed.iter().map(|name| printer(name, *name == OFFICE)).collect()));
        app.printer_papers_source = Some(Arc::new(|_| Vec::new()));
        app.default_paper_source = Some(Arc::new(|_| None));
        app.open_bytes(&egui::Context::default(), "drawing.pdf", None, bytes).unwrap();
    })
}

/// The app with the starter rules, these printers installed, these settings and this document open.
fn harness_with(pages: &[(u32, u32)], installed: &'static [&'static str], settings: Option<&str>) -> Rig {
    let settings = settings.map(str::to_string);
    rig_with(pages, installed, move |app| {
        if let Some(json) = &settings {
            restore(app, json);
        }
        app.use_print_rules(PrinterRules::starter());
    })
}

fn harness(pages: &[(u32, u32)]) -> Rig {
    harness_with(pages, ALL, None)
}

/// Open Print and wait for the printer list, which arrives on a job of the host.
fn open_print(h: &mut Rig) {
    h.open();
    h.settle();
    assert!(!h.hosted().state().discovering(), "the printer list arrived");
}

fn paper(name: &str) -> usize {
    paper_named(name).unwrap()
}

fn is_print_enabled(h: &Rig) -> bool {
    !h.get_by_role_and_label(Role::Button, "Print").accesskit_node().is_disabled()
}

/// Sets a row of the open dialog as `ui.dialog.set` does, and says whether the dialog took it.
fn try_set(h: &mut Rig, field: &str, value: serde_json::Value) -> Result<(), String> {
    let ctx = h.ctx.clone();
    let id = h.state().dialogs.open_dialogs().last().expect("a dialog is open").id;
    let set = h.state_mut().dialogs.set_json_field(&ctx, id, field, value);
    h.run_steps(2);
    set
}

/// Picks a printer as the Printer list does, then lets its reads finish.
fn choose_printer(h: &mut Rig, printer: &str) {
    h.pick(Some(printer));
    h.settle();
}

/// Picks a paper as the Paper list does.
fn choose_paper(h: &mut Rig, name: &str) {
    h.set("paper", json!(name));
    h.settle();
}

#[test]
fn the_dialog_preselects_the_printer_paper_and_actual_size_and_says_why() {
    for (page, want_paper, want_printer, reason) in [
        (ARCH_C, "ARCH C", CANON_C, "18 x 24 detected: Canon TX-3200 18x24"),
        ((1728, 1296), "ARCH C", CANON_C, "18 x 24 detected: Canon TX-3200 18x24"),
        (ARCH_D, "ARCH D", CANON_D, "24 x 36 detected: Canon TX-3200"),
    ] {
        let mut h = harness(&[page]);
        open_print(&mut h);
        let d = &h.state().print_draft;
        assert_eq!(d.printer.as_deref(), Some(want_printer), "{page:?}");
        assert_eq!(d.paper, paper(want_paper), "{page:?}");
        assert_eq!((d.handling, d.size), (PrintHandling::Size, SizeMode::Actual), "{page:?}");
        assert_eq!(h.destination(), Destination::Printer(want_printer.into()), "the panel shows it: {page:?}");
        h.get_by_label(reason);
        assert!(is_print_enabled(&h));
    }
}

#[test]
fn office_sizes_go_to_the_office_printer_and_keep_their_layout() {
    let mut h = harness(&[LETTER]);
    open_print(&mut h);
    let d = &h.state().print_draft;
    assert_eq!(d.printer.as_deref(), Some(OFFICE));
    assert_eq!(d.paper, paper("Letter"));
    assert_eq!(d.size, SizeMode::Fit, "only wide-format drawings default to actual size");
    h.get_by_label("Letter detected: HP LaserJet M607 [F35101]");
}

/// The reported bug: the paper saved from the last print stood in for the size in the file.
#[test]
fn the_last_used_paper_never_overrides_the_detected_size() {
    let mut h = harness_with(&[ARCH_C], ALL, Some(r#"{"print_paper":"US Letter"}"#));
    open_print(&mut h);
    assert_eq!(h.state().print_draft.paper, paper("ARCH C"));
    let mut h = harness_with(&[ARCH_D], ALL, Some(r#"{"print_paper":"ARCH C (18 x 24 in)"}"#));
    open_print(&mut h);
    assert_eq!(h.state().print_draft.paper, paper("ARCH D"));
}

#[test]
fn what_the_rules_preselected_is_not_remembered_as_the_last_paper() {
    let mut h = harness_with(&[ARCH_C], ALL, Some(r#"{"print_paper":"A4"}"#));
    open_print(&mut h);
    assert_eq!(h.state().print_draft.paper, paper("ARCH C"));
    let saved = h.state().settings_snapshot();
    assert_eq!(saved.print.print_paper.as_deref(), Some("A4"), "nothing was printed on ARCH C");
}

/// A size no rule covers: its own paper when it has one, the printer asked for.
#[test]
fn a_standard_size_with_no_rule_asks_for_a_printer_and_keeps_its_paper() {
    let mut h = harness_with(&[(1584, 2448)], ALL, Some(r#"{"print_paper":"US Letter"}"#));
    open_print(&mut h);
    let d = &h.state().print_draft;
    assert_eq!(d.printer, None, "not the default printer, not the last one");
    assert_eq!(d.paper, paper("ANSI D"));
    h.get_by_label("22 x 34 detected, and no printer rule covers it. Choose a printer.");
    assert_eq!(h.destination(), Destination::Printer(String::new()), "the panel asks for a printer");
    assert!(!is_print_enabled(&h));
    let ctx = h.ctx.clone();
    assert!(h.state_mut().print_now(&ctx).is_err(), "print_now refuses too");
}

/// Office-size pages no rule covers go to the default printer, then to the office printer used
/// last, without asking and without a warning.
#[test]
fn letter_pages_no_rule_covers_go_to_the_usual_printer() {
    const SHARP: &str = "Sharp MX-3070V";
    const WITH_SHARP: &[&str] = &[OFFICE, CANON_D, CANON_C, SHARP];
    let mut h = rig_with(&[LETTER], WITH_SHARP, |app| {
        let rules = PrinterRules::starter().rules.into_iter().filter(|r| r.printer != OFFICE).collect();
        app.use_print_rules(PrinterRules { rules });
    });
    let sent: Arc<Mutex<Vec<spool::Job>>> = Arc::default();
    let spooled = sent.clone();
    h.state_mut().spooler = Some(Arc::new(move |_pdf: &[u8], job: &spool::Job| {
        spooled.lock().unwrap().push(job.clone());
        Ok(String::new())
    }));
    open_print(&mut h);
    assert_eq!(h.state().print_draft.printer.as_deref(), Some(OFFICE), "the default printer");
    h.get_by_label(&format!("Letter detected. It has no printer rule, so it goes to {OFFICE}, the default printer."));
    assert!(is_print_enabled(&h));

    choose_printer(&mut h, SHARP);
    assert!(is_print_enabled(&h), "no rule to go against");
    h.ok();
    h.settle();
    assert_eq!(sent.lock().unwrap()[0].printer.as_deref(), Some(SHARP));

    open_print(&mut h);
    assert_eq!(h.state().print_draft.printer.as_deref(), Some(SHARP), "the printer used last");
    assert!(is_print_enabled(&h));
}

/// A size that is no paper at all takes the last paper, and says so.
#[test]
fn a_size_no_paper_matches_uses_the_last_paper_and_says_so() {
    let mut h = harness_with(&[(1440, 2160)], ALL, Some(r#"{"print_paper":"ARCH D (24 x 36 in)"}"#));
    open_print(&mut h);
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper), (None, paper("ARCH D")));
    h.get_by_label("20 x 30 in detected. This isn't a standard paper, and no printer rule covers it. Choose a printer. The paper shown is the last one used: ARCH D (24 x 36 in).");
}

#[test]
fn a_rule_for_a_missing_printer_asks_instead_of_falling_back() {
    let mut h = harness_with(&[ARCH_C], &[OFFICE, CANON_D], None);
    open_print(&mut h);
    let d = &h.state().print_draft;
    assert_eq!(d.printer, None, "neither the default printer nor the other roll's");
    assert_eq!(d.paper, paper("ARCH C"));
    assert_eq!(h.destination(), Destination::Printer(String::new()), "the dialog's own fallback doesn't stand");
    h.get_by_label("18 x 24 detected, but the printer rule names Canon TX-3200 18x24, which isn't installed. Choose a printer.");
    assert!(!is_print_enabled(&h));

    // Choosing one lets the job go: the choice stands for this job, and no warning is due.
    choose_printer(&mut h, CANON_D);
    assert_eq!(h.state().print_draft.printer.as_deref(), Some(CANON_D));
    assert!(is_print_enabled(&h));
}

#[test]
fn a_changed_selection_of_pages_chooses_again() {
    let mut h = harness(&[ARCH_C, LETTER]);
    open_print(&mut h);
    h.set("which", json!("range"));
    h.set("range", json!("2"));
    h.settle();
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper), (Some(OFFICE), paper("Letter")));
    h.set("range", json!("1"));
    h.settle();
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper, d.size), (Some(CANON_C), paper("ARCH C"), SizeMode::Actual));
    // A range being typed that isn't valid keeps what was chosen.
    // Typed in one pass, as keys land: "1-" on the way to "99".
    let ctx = h.ctx.clone();
    let id = h.state().dialogs.open_dialogs().last().expect("a dialog is open").id;
    for typed in ["1-", "99"] {
        h.state_mut().dialogs.set_json_field(&ctx, id, "range", json!(typed)).unwrap();
    }
    h.settle();
    assert_eq!(h.state().print_draft.printer.as_deref(), Some(CANON_C));
}

/// The person can override both for the job; the next print starts from the rules again.
#[test]
fn a_manual_choice_stands_for_this_job_only() {
    let mut h = harness(&[ARCH_C]);
    open_print(&mut h);
    choose_printer(&mut h, OFFICE);
    choose_paper(&mut h, "Tabloid");
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper), (Some(OFFICE), paper("Tabloid")));
    h.run_steps(3);
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper), (Some(OFFICE), paper("Tabloid")), "stays through further frames");

    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(2);
    assert!(!h.is_open());
    open_print(&mut h);
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper), (Some(CANON_C), paper("ARCH C")));
}

#[test]
fn the_size_chosen_for_a_drawing_doesnt_carry_over_to_an_office_page() {
    let mut h = harness(&[ARCH_C]);
    open_print(&mut h);
    assert_eq!(h.state().print_draft.size, SizeMode::Actual);
    h.close();
    let ctx = h.ctx.clone();
    h.state_mut().open_bytes(&ctx, "memo.pdf", None, drawing(&[LETTER])).unwrap();
    h.run_steps(3);
    open_print(&mut h);
    assert_eq!(h.state().print_draft.size, SizeMode::Fit);
}

#[test]
fn without_rules_the_dialog_is_upstreams() {
    let mut h = rig_with(&[ARCH_C], &[OFFICE, CANON_C], |_| {});
    open_print(&mut h);
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper), (Some(OFFICE), 0));
    assert!(!d.routing.active);
    assert!(h.is_open());
    assert!(h.query_by_label("Printer rules…").is_none(), "no rules, no rules section");
}

/// Rules are data: another office, other printers.
#[test]
fn the_rules_decide_not_the_printer_names_in_the_code() {
    let mut h = rig_with(&[ARCH_C], &["Plotter 7", OFFICE], |app| {
        app.use_print_rules(PrinterRules { rules: vec![PrinterRule { paper: "ARCH C".into(), printer: "Plotter 7".into() }] });
    });
    open_print(&mut h);
    assert_eq!(h.state().print_draft.printer.as_deref(), Some("Plotter 7"));
}

/// The reported waste: ARCH C sent to the printer set up for the 36 inch roll went without a word.
#[test]
fn the_wrong_printer_warns_before_sending_and_one_click_fixes_it() {
    let mut h = harness(&[ARCH_C]);
    open_print(&mut h);
    assert!(h.query_by_label("Print anyway").is_none(), "nothing to warn about yet");
    choose_printer(&mut h, CANON_D);
    h.get_by_label(
        "These pages are 18 x 24, which the printer rules send to Canon TX-3200 18x24. You have selected Canon TX-3200, ARCH C (18 x 24 in).",
    );
    h.get_by_role_and_label(Role::CheckBox, "Print anyway");
    assert!(!is_print_enabled(&h), "sending against the rules is a choice to make");

    h.get_by_role_and_label(Role::Button, "Use Canon TX-3200 18x24, ARCH C (18 x 24 in)").click();
    h.settle();
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper), (Some(CANON_C), paper("ARCH C")));
    assert_eq!(h.destination(), Destination::Printer(CANON_C.into()));
    assert!(h.query_by_label("Print anyway").is_none());
    assert!(is_print_enabled(&h));
}

/// The reported bug, as an override: Letter on the 24 inch roll.
#[test]
fn the_wrong_paper_warns_and_the_fix_restores_the_size_and_actual_size() {
    let mut h = harness(&[ARCH_C]);
    open_print(&mut h);
    choose_paper(&mut h, "US Letter");
    h.get_by_role_and_label(Role::CheckBox, "Print anyway");
    h.get_by_role_and_label(Role::Button, "Use Canon TX-3200 18x24, ARCH C (18 x 24 in)").click();
    h.settle();
    let d = &h.state().print_draft;
    assert_eq!((d.paper, d.size), (paper("ARCH C"), SizeMode::Actual));
    assert!(h.query_by_label("Print anyway").is_none());
}

/// Print anyway honours the override: the warning doesn't block the person's choice once they
/// confirm it, and the job goes where they chose.
#[test]
fn printing_past_a_warning_sends_what_was_chosen() {
    let mut h = harness(&[ARCH_C]);
    let sent: Arc<Mutex<Vec<spool::Job>>> = Arc::default();
    let spooled = sent.clone();
    h.state_mut().spooler = Some(Arc::new(move |_pdf: &[u8], job: &spool::Job| {
        spooled.lock().unwrap().push(job.clone());
        Ok(String::new())
    }));
    open_print(&mut h);
    choose_printer(&mut h, CANON_D);
    choose_paper(&mut h, "US Legal");
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper), (Some(CANON_D), paper("Legal")));
    assert!(!is_print_enabled(&h));
    h.get_by_role_and_label(Role::CheckBox, "Print anyway").click();
    h.run_steps(3);
    assert!(is_print_enabled(&h), "confirmed");
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper), (Some(CANON_D), paper("Legal")), "the choice stands");
    h.ok();
    h.settle();
    let jobs = sent.lock().unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].printer.as_deref(), Some(CANON_D));
    assert!(jobs[0].options.iter().any(|(key, value)| key == "media" && value == "Legal"), "{:?}", jobs[0].options);
}

#[test]
fn save_as_pdf_goes_against_no_rule() {
    let mut h = harness(&[ARCH_C]);
    open_print(&mut h);
    h.pick(None);
    h.settle();
    assert_eq!(h.destination(), Destination::File);
    assert!(h.state().print_draft.routing.conflict.is_none());
    assert!(h.query_by_label("Print anyway").is_none());
}

/// A choice the person was asked to make carries no warning.
#[test]
fn choosing_for_a_size_with_no_rule_is_not_a_conflict() {
    let mut h = harness(&[(1584, 2448)]);
    open_print(&mut h);
    choose_printer(&mut h, CANON_D);
    assert!(h.state().print_draft.routing.conflict.is_none());
    assert!(is_print_enabled(&h));
}

#[test]
fn mixed_sizes_show_the_breakdown_and_offer_separate_jobs() {
    let mut h = harness(&[ARCH_C, LETTER, (1728, 1296), ARCH_D]);
    open_print(&mut h);
    h.get_by_label("Mixed page sizes: 2 pages 18 x 24, 1 page Letter, 1 page 24 x 36.");
    h.get_by_label("Send each size to its printer (3 separate jobs)");
    h.get_by_label("Print every page on one paper");
    h.get_by_label("Print sends 3 jobs, one for each size.");
    assert!(is_print_enabled(&h));

    let d = &h.state().print_draft;
    let rows: Vec<(Option<&str>, usize)> = d.routing.rows.iter().map(|r| (r.printer.as_deref(), r.paper)).collect();
    assert_eq!(rows, [(Some(CANON_C), paper("ARCH C")), (Some(OFFICE), paper("Letter")), (Some(CANON_D), paper("ARCH D"))]);
    assert_eq!(d.printer, None, "no one printer takes them all");
}

#[test]
fn a_size_with_no_rule_in_a_mixed_document_holds_every_job_until_chosen() {
    let mut h = harness(&[ARCH_C, (1584, 2448)]);
    open_print(&mut h);
    h.get_by_label("Print sends 2 jobs, one for each size.");
    assert!(!is_print_enabled(&h), "one size has no printer yet");
    let ctx = h.ctx.clone();
    assert!(h.state_mut().print_now(&ctx).is_err());
    h.set("atlas.size.1.printer", json!(CANON_D));
    h.settle();
    assert!(is_print_enabled(&h));
    assert!(h.state().print_draft.routing.rows[1].conflict.is_none(), "chosen when asked: no warning");
}

#[test]
fn a_row_override_warns_and_its_fix_restores_the_rule() {
    let mut h = harness(&[ARCH_C, LETTER]);
    open_print(&mut h);
    h.set("atlas.size.0.printer", json!(CANON_D));
    h.settle();
    h.get_by_role_and_label(Role::CheckBox, "Send 2 jobs anyway");
    assert!(!is_print_enabled(&h));
    h.get_by_role_and_label(Role::Button, "Use Canon TX-3200 18x24, ARCH C (18 x 24 in)").click();
    h.settle();
    assert!(h.query_by_label("Send 2 jobs anyway").is_none());
    assert!(is_print_enabled(&h));
    assert_eq!(h.state().print_draft.routing.rows[0].printer.as_deref(), Some(CANON_C));
}

/// Putting every page on one paper is the person's choice, and then it asks like any other.
#[test]
fn one_paper_for_a_mixed_document_must_be_chosen_and_then_asks_for_the_printer() {
    let mut h = harness_with(&[ARCH_C, LETTER], ALL, Some(r#"{"print_paper":"Tabloid"}"#));
    open_print(&mut h);
    h.get_by_role_and_label(Role::RadioButton, "Print every page on one paper").click();
    h.settle();
    let d = &h.state().print_draft;
    assert!(!d.routing.split);
    assert_eq!((d.printer.as_deref(), d.paper), (None, paper("Tabloid")));
    assert!(!is_print_enabled(&h), "the rules can't say which printer");
    assert_eq!(h.destination(), Destination::Printer(String::new()));
    choose_printer(&mut h, OFFICE);
    assert!(is_print_enabled(&h));
    // And back again.
    h.get_by_role_and_label(Role::RadioButton, "Send each size to its printer (2 separate jobs)").click();
    h.settle();
    assert!(h.state().print_draft.routing.split);
    h.get_by_label("Print sends 2 jobs, one for each size.");
}

#[test]
fn a_booklet_of_mixed_pages_is_one_job_on_one_paper() {
    let mut h = harness(&[ARCH_C, LETTER]);
    open_print(&mut h);
    h.set("handling", json!("booklet"));
    h.settle();
    assert!(!h.state().print_draft.routing.split);
}

/// A file with more sizes than can be sent apart doesn't offer it, and doesn't choose for them.
#[test]
fn too_many_sizes_to_send_apart_ask_for_one_paper() {
    let sizes: Vec<(u32, u32)> = (0..20).map(|i| (300 + i * 7, 500 + i * 7)).collect();
    let mut h = harness(&sizes);
    open_print(&mut h);
    let d = &h.state().print_draft;
    assert!(!d.routing.split && d.routing.rows.is_empty());
    assert_eq!(d.printer, None);
    assert!(!is_print_enabled(&h));
}

/// The app with a rules file, as the desktop app has one.
fn harness_with_rules_file(file: std::path::PathBuf, pages: &[(u32, u32)]) -> Rig {
    rig_with(pages, ALL, move |app| app.use_print_rules_file(file))
}

fn temp_rules_file(test: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("atlas-print-rules-ui-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("print-rules.json")
}

/// Whether the Preferences window is on screen: its search field shows while it is open.
fn preferences_shown(h: &Rig) -> bool {
    h.query_by_role_and_label(Role::TextInput, "Search settings").is_some()
}

/// Open Preferences and wait for the printer list its rules page asks for.
fn open_preferences(h: &mut Rig) {
    h.state_mut().open_preferences();
    // The page asks for the list on its first pass; the host's job reads it, and the next pass records it.
    for _ in 0..10 {
        h.jobs.run_all();
        h.run_steps(1);
    }
    h.run_steps(4);
    assert!(preferences_shown(h));
}

/// The node a person presses: not the text that names it.
fn control<'h>(h: &'h Rig, label: &'h str) -> egui_kittest::Node<'h> {
    h.get_all_by(|node| !node.is_hidden() && node.role() != Role::Label && node.label().as_deref() == Some(label)).next().unwrap()
}

fn press(h: &mut Rig, label: &str) {
    control(h, label).scroll_to_me();
    h.run_steps(3);
    control(h, label).click();
    h.run_steps(4);
}

#[test]
fn preferences_edit_the_rules_the_print_dialog_follows() {
    let file = temp_rules_file("edit");
    let mut h = harness_with_rules_file(file.clone(), &[ARCH_C]);
    open_preferences(&mut h);
    assert!(h.query_all_by_label("Printer rules").next().is_some());
    assert_eq!(control(&h, "Printer of rule 1").value().as_deref(), Some(CANON_C), "the starter rules");

    // Send ARCH C to the other printer, and that is what is saved and followed.
    press(&mut h, "Printer of rule 1");
    h.get_all_by(|node| node.role() == Role::ListBoxOption && node.label().as_deref() == Some(CANON_D)).next().unwrap().click();
    h.run_steps(4);
    let saved = PrinterRules::load(&file);
    assert_eq!((saved.rules.printer_for(paper("ARCH C")), saved.problem), (Some(CANON_D), None));

    press(&mut h, "OK");
    assert!(!preferences_shown(&h));
    open_print(&mut h);
    assert_eq!(h.state().print_draft.printer.as_deref(), Some(CANON_D));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn rules_can_be_added_removed_and_restored() {
    let file = temp_rules_file("rows");
    let mut h = harness_with_rules_file(file.clone(), &[ARCH_C]);
    open_preferences(&mut h);
    press(&mut h, "Remove");
    assert_eq!(PrinterRules::load(&file).rules.printer_for(paper("ARCH C")), None, "the first rule is gone");

    press(&mut h, "Add rule");
    let rows = PrinterRules::starter().rules.len();
    let last = format!("Printer of rule {rows}");
    assert_eq!(control(&h, &last).value().as_deref().unwrap_or(""), "", "the new rule has no printer yet");
    assert_eq!(PrinterRules::load(&file).rules.rules.len(), rows - 1, "a rule with no printer isn't saved yet");

    press(&mut h, "Restore starting rules");
    assert_eq!(PrinterRules::load(&file).rules, PrinterRules::starter());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_rules_file_that_cant_be_read_says_so_and_asks() {
    let file = temp_rules_file("broken");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{ broken").unwrap();
    let mut h = harness_with_rules_file(file.clone(), &[ARCH_C]);
    open_print(&mut h);
    assert_eq!(h.state().print_draft.printer, None, "no guess at a printer");
    assert!(h.state().print_draft.routing.rules_problem.as_deref().unwrap().contains("can't be used"));
    assert!(h.has_note("atlas.problem"), "the dialog says so");
    assert!(!is_print_enabled(&h));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken", "opening Print doesn't rewrite it");
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn the_print_dialog_links_to_the_rules() {
    let mut h = harness(&[ARCH_C]);
    open_print(&mut h);
    h.get_by_role_and_label(Role::Button, "Printer rules…").click();
    h.run_steps(6);
    assert!(!h.is_open(), "Print makes way for Preferences");
    assert!(preferences_shown(&h));
    assert!(h.query_all_by_label("Printer rules").next().is_some());
}

/// Windows moved the default printer since the last job: said once, and the setting is untouched.
#[test]
fn a_default_printer_windows_moved_is_explained_once() {
    let moved = r#"{"print_default_seen":"HP Old"}"#;
    let mut h = harness_with(&[ARCH_C], ALL, Some(moved));
    h.state_mut().assume_windows_manages_default_printer(true);
    open_print(&mut h);
    let note = h.state().print_draft.routing.default_note.clone().unwrap();
    assert!(note.contains("from HP Old to HP LaserJet M607 [F35101]") && note.contains("Let Windows manage my default printer"), "{note}");
    h.get_by_label(note.as_str());

    // Kept across a restart, so it isn't said again.
    let saved = h.state().settings_snapshot();
    h.close();
    open_print(&mut h);
    assert_eq!(h.state().print_draft.routing.default_note, None, "said once");
    let mut restarted = rig_with(&[ARCH_C], ALL, move |app| {
        app.apply_settings(&saved);
        app.use_print_rules(PrinterRules::starter());
    });
    restarted.state_mut().assume_windows_manages_default_printer(true);
    open_print(&mut restarted);
    assert_eq!(restarted.state().print_draft.routing.default_note, None, "said once, across sessions");
}

#[test]
fn a_default_printer_the_user_manages_needs_no_note() {
    let mut h = harness_with(&[ARCH_C], ALL, Some(r#"{"print_default_seen":"HP Old"}"#));
    h.state_mut().assume_windows_manages_default_printer(false);
    open_print(&mut h);
    assert_eq!(h.state().print_draft.routing.default_note, None);
}

/// Mixed rows make the settings tall: Print stays reachable on a small screen.
#[test]
fn print_stays_on_a_small_screen_with_mixed_sizes() {
    let mut h = harness(&[ARCH_C, LETTER, ARCH_D]);
    h.set_size(egui::vec2(1100.0, 640.0));
    h.run_steps(2);
    open_print(&mut h);
    h.run_steps(6);
    h.get_by_label("Print sends 3 jobs, one for each size.");
    let send = h.get_by_role_and_label(Role::Button, "Print");
    let bounds = send.accesskit_node().bounding_box().unwrap();
    assert!(bounds.y1 <= 640.0, "the button is on screen: {bounds:?}");
}

/// The app with the starter rules, whose printers' drivers say which papers they take: the office
/// printer has nothing wider than Legal.
fn harness_knowing_papers(pages: &[(u32, u32)]) -> Rig {
    const LETTER_UM: (u32, u32) = (215_900, 279_400);
    const LEGAL_UM: (u32, u32) = (215_900, 355_600);
    const ARCH_C_UM: (u32, u32) = (457_200, 609_600);
    const ARCH_D_UM: (u32, u32) = (609_600, 914_400);
    rig_with(pages, ALL, |app| {
        app.use_print_rules(PrinterRules::starter());
        let mut papers = std::collections::BTreeMap::new();
        papers.insert(OFFICE.to_string(), DriverPapers::new([LETTER_UM, LEGAL_UM], Some(LETTER_UM)).unwrap());
        let rolls = [LETTER_UM, LEGAL_UM, ARCH_C_UM, ARCH_D_UM];
        papers.insert(CANON_C.to_string(), DriverPapers::new(rolls, Some(ARCH_C_UM)).unwrap());
        papers.insert(CANON_D.to_string(), DriverPapers::new(rolls, Some(ARCH_D_UM)).unwrap());
        app.assume_printer_papers(papers);
    })
}

/// An 18 x 24 drawing sent to the office printer for a small copy: Letter, scaled to fit, and the
/// Paper list holds only what that printer takes. Back on the plotter, nothing has been lost.
#[test]
fn a_printer_without_the_paper_gets_a_paper_it_takes_and_the_dialog_says_so() {
    const NOTE: &str = "ARCH C isn't available on this printer, so this uses US Letter, scaled to fit.";
    let mut h = harness_knowing_papers(&[ARCH_C]);
    open_print(&mut h);
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper, d.size), (Some(CANON_C), paper("ARCH C"), SizeMode::Actual));
    assert!(h.query_by_label(NOTE).is_none());

    choose_printer(&mut h, OFFICE);
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper, d.size), (Some(OFFICE), paper("US Letter"), SizeMode::Fit));
    h.get_by_label(NOTE);
    h.get_by_role_and_label(Role::CheckBox, "Print anyway");
    assert!(h.get_by_role_and_label(Role::Button, "Match page at 100%").accesskit_node().is_disabled(), "the page's own paper isn't on this printer");

    // The Paper list, opened as a person opens it, holds what this printer takes.
    h.get_by_role_and_label(Role::ComboBox, "Paper").click();
    h.run_steps(2);
    h.get_by_label("US Legal");
    assert!(h.query_by_label("ARCH C (18 x 24 in)").is_none(), "not offered");
    assert!(h.query_by_label("Tabloid").is_none(), "not offered");
    h.get_all_by(|node| node.role() == Role::ListBoxOption && node.label().as_deref() == Some("US Letter")).next().unwrap().click();
    h.run_steps(3);
    assert!(try_set(&mut h, "paper", json!("Tabloid")).is_err(), "nor can automation choose it");
    assert!(!h.state().print_draft.routing.paper_changed, "the paper wasn't changed by hand");

    choose_printer(&mut h, CANON_C);
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper, d.size), (Some(CANON_C), paper("ARCH C"), SizeMode::Actual));
    assert!(h.query_by_label(NOTE).is_none());
    assert!(h.query_by_label("Print anyway").is_none());
}

/// The next print starts from the rules, and doesn't remember a paper nobody chose.
#[test]
fn the_switch_lasts_for_this_job_only() {
    let mut h = harness_knowing_papers(&[ARCH_C]);
    open_print(&mut h);
    choose_printer(&mut h, OFFICE);
    assert_eq!(h.state().print_draft.paper, paper("US Letter"));
    h.close();
    open_print(&mut h);
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper, d.size), (Some(CANON_C), paper("ARCH C"), SizeMode::Actual));
    assert_eq!(d.routing.paper_swap, None);
}

#[test]
fn drivers_that_say_nothing_leave_every_paper_on_offer() {
    let mut h = harness(&[ARCH_C]);
    open_print(&mut h);
    choose_printer(&mut h, OFFICE);
    let d = &h.state().print_draft;
    assert_eq!((d.printer.as_deref(), d.paper, d.size), (Some(OFFICE), paper("ARCH C"), SizeMode::Actual));
    assert!(try_set(&mut h, "paper", json!("Tabloid")).is_ok(), "offered");
}
