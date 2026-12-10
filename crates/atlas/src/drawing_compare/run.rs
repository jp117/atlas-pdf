//! Compare two issues of a drawing set from their files: read each page's words, pair the sheets,
//! render each pair, line it up, find the changes, and build the overlay.

use std::sync::Arc;

use pdfcraft_cos::Document;
use pdfcraft_render::{PageRenderer, RenderConfig, RenderRequest, RequestKind};

use super::overlay::{self, OverlaySheet};
use super::{Change, ChangeKind, Differences, Gray, Pair, Word};

/// One issue of the set.
#[derive(Clone, Debug)]
pub struct Source {
    /// The file as it is now (with unsaved edits).
    pub bytes: Arc<Vec<u8>>,
    pub password: Option<String>,
}

/// What to compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Leave sheets with no changes out of the overlay.
    pub changed_only: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { changed_only: true }
    }
}

/// One sheet's result.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct SheetResult {
    /// The sheet number, or the page number when none was found.
    pub sheet: String,
    /// The sheet's page in each issue (0-based).
    pub old_page: Option<usize>,
    pub new_page: Option<usize>,
    /// How far the old issue was moved to line up with the new, in points.
    pub shift: [f32; 2],
    pub changes: Vec<Change>,
    /// Its page in the overlay (0-based), when it has one.
    pub overlay_page: Option<usize>,
}

impl SheetResult {
    /// How many of its changes are of `kind`.
    pub fn count(&self, kind: ChangeKind) -> usize {
        self.changes.iter().filter(|c| c.kind == kind).count()
    }

    /// Whether the sheet changed: a change found, or a sheet only one issue has.
    pub fn changed(&self) -> bool {
        !self.changes.is_empty() || self.old_page.is_none() || self.new_page.is_none()
    }
}

/// The whole comparison.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub sheets: Vec<SheetResult>,
    /// The overlay PDF; `None` when no sheet is in it (nothing changed and only changed sheets
    /// were asked for).
    pub overlay: Option<Vec<u8>>,
}

impl Outcome {
    pub fn changed_sheets(&self) -> usize {
        self.sheets.iter().filter(|s| s.changed()).count()
    }

    pub fn changes(&self) -> usize {
        self.sheets.iter().map(|s| s.changes.len()).sum()
    }
}

/// Pages rendered no wider or taller than this many pixels for comparing: a 48 × 36 inch sheet
/// is compared at 72 dpi, a larger one at less.
const MAX_SIDE: f32 = 4000.0;

/// Search this far, in points, for the shift that lines a reissued sheet up.
const MAX_SHIFT: f32 = 72.0;

struct Issue {
    doc: Document,
    renderer: PageRenderer,
    /// Each page's displayed size in points.
    sizes: Vec<[f32; 2]>,
}

impl Issue {
    fn open(src: &Source) -> Result<Issue, String> {
        let doc = Document::open_with_password(src.bytes.clone(), src.password.as_deref()).map_err(|e| e.to_string())?;
        let sizes = pdfcraft_model::pages(&doc)
            .iter()
            .map(|p| {
                let c = p.crop(&doc);
                let unit = p.user_unit(&doc);
                let (w, h) = (((c[2] - c[0]).abs() * unit) as f32, ((c[3] - c[1]).abs() * unit) as f32);
                if p.rotation(&doc).rem_euclid(180) == 90 { [h, w] } else { [w, h] }
            })
            .collect();
        let config = RenderConfig { password: src.password.as_deref().map(Arc::from), ..Default::default() };
        Ok(Issue { doc, renderer: PageRenderer::new(src.bytes.clone(), config), sizes })
    }

    /// A page's words, in view space.
    fn words(&mut self, page: usize) -> Vec<Word> {
        let r = self.renderer.render(RenderRequest { page, kind: RequestKind::Text, scale: 1.0, ..Default::default() });
        r.text.map(|t| words_of(&t)).unwrap_or_default()
    }

    /// A page in gray, `scale` pixels per point; `None` when it can't be rendered.
    fn gray(&mut self, page: usize, scale: f32) -> Option<Gray> {
        let r = self.renderer.render(RenderRequest { page, scale, ..Default::default() });
        if r.error.is_some() {
            return None;
        }
        let px = r
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[r, g, b, _]| ((u32::from(*r) * 30 + u32::from(*g) * 59 + u32::from(*b) * 11) / 100) as u8)
            .collect();
        Some(Gray { width: r.width, height: r.height, scale, px })
    }
}

/// A page's words: glyphs joined until a space, a word break or a new line.
fn words_of(text: &pdfcraft_render::PageText) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut last_line = u32::MAX;
    let mut gap = true;
    for (i, g) in text.glyphs.iter().enumerate() {
        if g.text.trim().is_empty() {
            gap = true;
            continue;
        }
        let line = text.line_of.get(i).copied().unwrap_or(0);
        let breaks = gap || line != last_line || text.space_before.get(i).copied().unwrap_or(false);
        gap = false;
        last_line = line;
        match out.last_mut() {
            Some(w) if !breaks => {
                w.text.push_str(&g.text);
                w.rect = super::union(w.rect, g.rect);
            }
            _ => out.push(Word { text: g.text.clone(), rect: g.rect }),
        }
    }
    out
}

/// Compare `old` with `new`. `progress` hears (sheets done, sheets) after each sheet and stops the
/// comparison by returning `false`.
pub fn compare(old: &Source, new: &Source, options: Options, progress: &mut dyn FnMut(usize, usize) -> bool) -> Result<Outcome, String> {
    let mut a = Issue::open(old).map_err(|e| format!("the old set can't be read: {e}"))?;
    let mut b = Issue::open(new).map_err(|e| format!("the new set can't be read: {e}"))?;
    if a.sizes.is_empty() || b.sizes.is_empty() {
        return Err("a set has no pages".into());
    }
    let old_words: Vec<Vec<Word>> = (0..a.sizes.len()).map(|p| a.words(p)).collect();
    let new_words: Vec<Vec<Word>> = (0..b.sizes.len()).map(|p| b.words(p)).collect();
    let numbers = |words: &[Vec<Word>], sizes: &[[f32; 2]]| -> Vec<Option<String>> {
        words.iter().zip(sizes).map(|(w, s)| super::sheet_number(w, *s)).collect()
    };
    let (old_numbers, new_numbers) = (numbers(&old_words, &a.sizes), numbers(&new_words, &b.sizes));
    let pairs = super::pair_sheets(&old_numbers, &new_numbers);
    let total = pairs.len();
    let mut sheets = Vec::with_capacity(total);
    for (done, Pair { old: op, new: np }) in pairs.into_iter().enumerate() {
        let sheet = np
            .and_then(|p| new_numbers.get(p).cloned().flatten())
            .or_else(|| op.and_then(|p| old_numbers.get(p).cloned().flatten()))
            .unwrap_or_else(|| match (op, np) {
                (_, Some(p)) => format!("Page {}", p + 1),
                (Some(p), None) => format!("Old page {}", p + 1),
                (None, None) => String::new(),
            });
        let mut result = SheetResult { sheet, old_page: op, new_page: np, shift: [0.0, 0.0], changes: Vec::new(), overlay_page: None };
        if let (Some(op), Some(np)) = (op, np) {
            let size = b.sizes.get(np).copied().unwrap_or([0.0, 0.0]);
            let scale = (MAX_SIDE / size[0].max(size[1]).max(1.0)).min(1.0);
            if let (Some(g_old), Some(g_new)) = (a.gray(op, scale), b.gray(np, scale)) {
                let px = super::estimate_shift(&g_old, &g_new, (MAX_SHIFT * scale).round() as u32);
                let diff = Differences::of(&g_old, &g_new, px);
                result.shift = [px.0 as f32 / scale, px.1 as f32 / scale];
                let empty = Vec::new();
                let (ow, nw) = (old_words.get(op).unwrap_or(&empty), new_words.get(np).unwrap_or(&empty));
                result.changes = super::sheet_changes(ow, nw, &diff, result.shift);
            }
        }
        sheets.push(result);
        if !progress(done + 1, total) {
            return Err("the comparison was stopped".into());
        }
    }
    let mut shown = Vec::new();
    for s in sheets.iter_mut().filter(|s| s.changed() || !options.changed_only) {
        s.overlay_page = Some(shown.len());
        shown.push(OverlaySheet { old: s.old_page, new: s.new_page, shift: s.shift, label: s.sheet.clone(), changes: s.changes.clone() });
    }
    let overlay = if shown.is_empty() { None } else { Some(overlay::build(&a.doc, &b.doc, &shown)?) };
    Ok(Outcome { sheets, overlay })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PDF of 600 × 400 point pages, each drawn by its content stream with Helvetica as /F1.
    fn pdf(pages: &[String]) -> Arc<Vec<u8>> {
        let mut objects: Vec<String> =
            vec!["<< /Type /Catalog /Pages 2 0 R >>".into(), String::new(), "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into()];
        let mut kids = Vec::new();
        for content in pages {
            objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
            let stream = objects.len();
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 400] /Resources << /Font << /F1 3 0 R >> >> /Contents {stream} 0 R >>"
            ));
            kids.push(format!("{} 0 R", objects.len()));
        }
        objects[1] = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len());
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
        for o in offsets {
            out.extend(format!("{o:010} 00000 n \n").bytes());
        }
        out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).bytes());
        Arc::new(out)
    }

    /// A sheet: its number large in the bottom-right title block, a value, and a line.
    fn sheet(number: &str, value: &str, line_to: u32) -> String {
        format!(
            "BT /F1 24 Tf 480 20 Td ({number}) Tj ET BT /F1 10 Tf 60 300 Td (LOAD) Tj ET BT /F1 10 Tf 120 300 Td ({value}) Tj ET 2 w 60 100 m {line_to} 100 l S"
        )
    }

    fn source(pages: &[String]) -> Source {
        Source { bytes: pdf(pages), password: None }
    }

    #[test]
    fn a_reissue_with_reordered_sheets_reports_what_changed_on_each_and_overlays_them() {
        let old = source(&[sheet("E-101", "44.640", 300), sheet("E-102", "12", 300), sheet("E-103", "7", 300)]);
        // E-102 and E-101 swapped places; E-101's value changed, E-102 gained linework, E-103 was dropped.
        let new = source(&[sheet("E-102", "12", 400), sheet("E-101", "45.000", 300)]);
        let outcome = compare(&old, &new, Options::default(), &mut |_, _| true).expect("compared");
        let find = |n: &str| outcome.sheets.iter().find(|s| s.sheet == n).expect(n);
        let e101 = find("E-101");
        assert_eq!((e101.old_page, e101.new_page), (Some(0), Some(1)));
        let changed: Vec<(&str, &str)> =
            e101.changes.iter().filter(|c| c.kind == ChangeKind::Changed).map(|c| (c.old_text.as_str(), c.new_text.as_str())).collect();
        assert_eq!(changed, [("44.640", "45.000")]);
        assert!(e101.changes.iter().all(|c| c.kind == ChangeKind::Changed), "nothing else changed: {:?}", e101.changes);
        let e102 = find("E-102");
        assert!(e102.changes.iter().any(|c| c.kind == ChangeKind::Graphic), "the longer line: {:?}", e102.changes);
        assert!(e102.changes.iter().all(|c| c.kind == ChangeKind::Graphic));
        assert_eq!((find("E-103").old_page, find("E-103").new_page), (Some(2), None));
        let overlay = Document::open(Arc::new(outcome.overlay.expect("an overlay"))).expect("the overlay opens");
        let pages = pdfcraft_model::pages(&overlay);
        assert_eq!(pages.len(), 3, "every sheet changed");
        assert!(pages.iter().all(|p| p.dict.get(b"Annots").is_some()), "each page carries its changes as comments");
    }

    #[test]
    fn identical_sets_have_no_changes_and_no_overlay_of_changed_sheets() {
        let set = [sheet("E-101", "44.640", 300), sheet("E-102", "12", 300)];
        let outcome = compare(&source(&set), &source(&set), Options::default(), &mut |_, _| true).expect("compared");
        assert_eq!(outcome.changes(), 0);
        assert!(outcome.overlay.is_none());
        let all = compare(&source(&set), &source(&set), Options { changed_only: false }, &mut |_, _| true).expect("compared");
        assert!(all.overlay.is_some());
    }

    #[test]
    fn stopping_ends_the_comparison_and_unreadable_files_say_so() {
        let set = [sheet("E-101", "1", 300)];
        assert!(compare(&source(&set), &source(&set), Options::default(), &mut |_, _| false).is_err());
        let junk = Source { bytes: Arc::new(b"not a pdf".to_vec()), password: None };
        assert!(compare(&junk, &source(&set), Options::default(), &mut |_, _| true).is_err());
    }
}
