//! Project links (Atlas fork): the ArtCraft brand and community links are gone (the brand is not
//! licensed to forks); the Help menu and the About dialog credit PdfCraft, the project the app is
//! built on, and the About dialog shows the credits.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_engine::links;
use pdfcraft_ui_egui::PdfCraftApp;

use crate::support::AppHarness as _;

fn harness(setup: impl FnOnce(&mut PdfCraftApp) + 'static) -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        {
            let mut app = crate::control::new_app();
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            setup(&mut app);
            app
        }
    });
    h.run_steps(4);
    h
}

/// The address the next frames ask the system to open, if any.
fn opened_url(h: &mut Harness<'static, PdfCraftApp>) -> Option<String> {
    for _ in 0..8 {
        h.run_steps(1);
        let url = h.output().platform_output.commands.iter().find_map(|c| match c {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        });
        if url.is_some() {
            return url;
        }
    }
    None
}

#[test]
fn no_artcraft_brand_or_discord_on_the_home_screen() {
    let h = harness(|_| {});
    h.get_by_label_contains("Welcome to Atlas PDF");
    for label in ["Discord", "ArtCraft"] {
        assert!(h.query_by_label_contains(label).is_none(), "{label} is still shown");
    }
}

#[test]
fn about_dialog_credits_pdfcraft_without_the_brand() {
    let mut h = harness(|app| app.set_option(&egui::Context::default(), "dialog", "about").unwrap());
    settled(&mut h, "PdfCraft on GitHub");
    h.get_by_label_contains("Built on PdfCraft");
    for label in ["Discord", "ArtCraft"] {
        assert!(h.query_by_label_contains(label).is_none(), "{label} is still shown");
    }
    settled(&mut h, "PdfCraft on GitHub").click();
    assert_eq!(opened_url(&mut h).as_deref(), Some(links::GITHUB));
}

#[test]
fn help_commands_open_each_link() {
    for l in links::LINKS {
        let mut h = harness(|_| {});
        assert!(h.execute(l.command), "{}", l.command);
        assert_eq!(opened_url(&mut h).as_deref(), Some(l.url));
        assert_eq!(pdfcraft_engine::commands::command(l.command).unwrap().menu, Some("Help"));
    }
    for gone in ["help.discord", "help.app_page", "help.website"] {
        assert!(pdfcraft_engine::commands::command(gone).is_none(), "{gone} is still registered");
    }
}

/// Runs frames until the node labelled `label` exists and has stopped moving, then returns it. A table row is named by
/// its first cell, so a name may be the row's and its cell's: the first (outer) node is the one returned.
///
/// The About dialog is a modal centred on its own size, and switching tabs changes that size, so
/// for a few frames afterwards the modal grows and recentres and every control in it moves. A
/// fixed number of frames is a guess at how long that takes: it was too few after the 0.5.0
/// contributors refresh (78 names instead of 5) on some machines, the click on Table landed where
/// the button had been, and the table never opened (#671).
fn settled<'a>(h: &'a mut Harness<'static, PdfCraftApp>, label: &'a str) -> egui_kittest::Node<'a> {
    let mut last = None;
    for _ in 0..60 {
        h.run_steps(1);
        let now = h.query_all_by_label(label).next().map(|n| n.rect());
        if now.is_some() && now == last {
            return h.query_all_by_label(label).next().expect("the node was just found");
        }
        last = now;
    }
    panic!("{label:?} never appeared or never stopped moving");
}

#[test]
fn about_dialog_has_contributors_and_models_tabs() {
    let mut h = harness(|app| app.set_option(&egui::Context::default(), "dialog", "about").unwrap());
    settled(&mut h, "Contributors").click();
    // The owner is always in the compiled-in credits (contributors/contributors.json), shown by username.
    settled(&mut h, "@echelon");
    settled(&mut h, "Table").click();
    settled(&mut h, "PRs");
    settled(&mut h, "Display name").click();
    settled(&mut h, "Brandon Thomas");
    settled(&mut h, "Models").click();
    h.run_steps(4);
    assert!(h.query_all_by_label("Anthropic").count() >= 1);
}
