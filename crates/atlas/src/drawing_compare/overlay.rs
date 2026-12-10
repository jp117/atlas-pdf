//! The overlay: a new PDF with one page per compared sheet. The old issue's ink is drawn red and
//! the new issue's blue, multiplied together, so ink both issues share comes out black and only
//! what changed keeps a colour. Both sheets stay vector art, sharp at any zoom, and every change
//! found is a rectangle comment over its spot, so the Comments panel lists them.
//!
//! The tint works by drawing a sheet into an isolated transparency group on white and painting
//! the colour over it with the Screen blend mode (ISO 32000-2 §11.3.5): black turns to the
//! colour, white stays white. The new sheet's group is then drawn over the old one's with the
//! Multiply blend mode.

use pdfcraft_annot::{Meta, NewAnnotation, Shape, Style};
use pdfcraft_cos::{Dict, Document, ObjRef, Object, PdfString, SaveOptions, Stream};
use pdfcraft_organize::{LabelRange, LabelStyle};

use super::{Change, ChangeKind};

/// Ink only the old issue has.
pub const REMOVED: [f64; 3] = [0.86, 0.1, 0.1];
/// Ink only the new issue has.
pub const ADDED: [f64; 3] = [0.05, 0.35, 0.95];
/// A text change's box.
pub const CHANGED: [f64; 3] = [0.95, 0.55, 0.0];
/// A changed area of drawing's box.
pub const GRAPHIC: [f64; 3] = [0.6, 0.3, 0.85];

/// The comments' author and the overlay's title.
pub const AUTHOR: &str = "Drawing compare";

/// Most comments one overlay page carries; a sheet with more changes than this is better read
/// from its colours.
pub const MAX_COMMENTS: usize = 2000;

/// The colour of a change's comment.
pub fn colour(kind: ChangeKind) -> [f64; 3] {
    match kind {
        ChangeKind::Changed => CHANGED,
        ChangeKind::Added => ADDED,
        ChangeKind::Removed => REMOVED,
        ChangeKind::Graphic => GRAPHIC,
    }
}

/// One page of the overlay.
#[derive(Clone, Debug, PartialEq)]
pub struct OverlaySheet {
    /// The sheet's page in each issue (0-based).
    pub old: Option<usize>,
    pub new: Option<usize>,
    /// Moves the old issue onto the new, in points (x right, y down).
    pub shift: [f32; 2],
    /// The page's label: the sheet number.
    pub label: String,
    pub changes: Vec<Change>,
}

fn real_array(v: &[f64]) -> Object {
    Object::Array(v.iter().map(|x| Object::Real(*x)).collect())
}

fn extgstate(dst: &mut Document, mode: &str) -> ObjRef {
    let mut d = Dict::new();
    d.set(b"Type".to_vec(), Object::name("ExtGState"));
    d.set(b"BM".to_vec(), Object::name(mode));
    dst.add(Object::Dict(d))
}

/// `form`, drawn `at` (a translation in PDF space) and tinted `colour`, in a group `size` big.
fn tinted(dst: &mut Document, form: ObjRef, at: [f64; 2], colour: [f64; 3], size: (f64, f64), screen: ObjRef) -> ObjRef {
    let (w, h) = size;
    let mut group = Dict::new();
    group.set(b"S".to_vec(), Object::name("Transparency"));
    group.set(b"CS".to_vec(), Object::name("DeviceRGB"));
    // Isolated, so the white the group starts with is its own; not knockout, which hayro
    // composites wrongly.
    group.set(b"I".to_vec(), Object::Bool(true));
    let mut xobjects = Dict::new();
    xobjects.set(b"P".to_vec(), Object::Ref(form));
    let mut states = Dict::new();
    states.set(b"S".to_vec(), Object::Ref(screen));
    let mut resources = Dict::new();
    resources.set(b"XObject".to_vec(), Object::Dict(xobjects));
    resources.set(b"ExtGState".to_vec(), Object::Dict(states));
    let mut d = Dict::new();
    d.set(b"Type".to_vec(), Object::name("XObject"));
    d.set(b"Subtype".to_vec(), Object::name("Form"));
    d.set(b"BBox".to_vec(), real_array(&[0.0, 0.0, w, h]));
    d.set(b"Group".to_vec(), Object::Dict(group));
    d.set(b"Resources".to_vec(), Object::Dict(resources));
    let [r, g, b] = colour;
    let content =
        format!("1 g 0 0 {w:.3} {h:.3} re f q 1 0 0 1 {:.3} {:.3} cm /P Do Q /S gs {r:.3} {g:.3} {b:.3} rg 0 0 {w:.3} {h:.3} re f", at[0], at[1]);
    dst.add(Object::Stream(Stream::flate(d, content.as_bytes())))
}

/// A view-space box on a page `height` points tall, as a PDF rectangle, `pad` points bigger.
fn to_pdf(r: [f32; 4], height: f64, pad: f64) -> [f64; 4] {
    let [x0, y0, x1, y1] = r.map(f64::from);
    [x0.min(x1) - pad, height - y0.max(y1) - pad, x0.max(x1) + pad, height - y0.min(y1) + pad]
}

/// Build the overlay of `sheets` from the two issues. Returns the PDF's bytes.
pub fn build(old: &Document, new: &Document, sheets: &[OverlaySheet]) -> Result<Vec<u8>, String> {
    if sheets.is_empty() {
        return Err("no sheets to overlay".into());
    }
    let mut dst = Document::new_empty();
    let screen = extgstate(&mut dst, "Screen");
    let multiply = extgstate(&mut dst, "Multiply");
    let tree = dst.root().and_then(|r| dst.get(r).as_dict().and_then(|d| d.reference(b"Pages"))).ok_or("the new document has no page tree")?;
    let mut kids = Vec::new();
    let mut labels = Vec::new();
    let mut notes: Vec<(usize, f64, Vec<NewAnnotation>)> = Vec::new();
    for (index, sheet) in sheets.iter().enumerate() {
        let form = |dst: &mut Document, src: &Document, page: Option<usize>| {
            page.map(|p| pdfcraft_organize::page_as_form(dst, src, p).map_err(|e| e.to_string())).transpose()
        };
        let old_form = form(&mut dst, old, sheet.old)?;
        let new_form = form(&mut dst, new, sheet.new)?;
        let Some((w, h)) = new_form.or(old_form).map(|(_, size)| size) else { continue };
        let mut xobjects = Dict::new();
        let mut content = String::new();
        // The old sheet sits on the new one's top-left corner, moved by the shift.
        if let Some((form, (_, oh))) = old_form {
            let at = [f64::from(sheet.shift[0]), (h - oh) - f64::from(sheet.shift[1])];
            xobjects.set(b"Old".to_vec(), Object::Ref(tinted(&mut dst, form, at, REMOVED, (w, h), screen)));
            content.push_str("q /Old Do Q\n");
        }
        if let Some((form, _)) = new_form {
            xobjects.set(b"New".to_vec(), Object::Ref(tinted(&mut dst, form, [0.0, 0.0], ADDED, (w, h), screen)));
            content.push_str("q /M gs /New Do Q\n");
        }
        let mut states = Dict::new();
        states.set(b"M".to_vec(), Object::Ref(multiply));
        let mut resources = Dict::new();
        resources.set(b"XObject".to_vec(), Object::Dict(xobjects));
        resources.set(b"ExtGState".to_vec(), Object::Dict(states));
        let stream = dst.add(Object::Stream(Stream::flate(Dict::new(), content.as_bytes())));
        let mut page = Dict::new();
        page.set(b"Type".to_vec(), Object::name("Page"));
        page.set(b"Parent".to_vec(), Object::Ref(tree));
        page.set(b"MediaBox".to_vec(), real_array(&[0.0, 0.0, w, h]));
        page.set(b"Resources".to_vec(), Object::Dict(resources));
        page.set(b"Contents".to_vec(), Object::Ref(stream));
        kids.push(Object::Ref(dst.add(Object::Dict(page))));
        labels.push(LabelRange { start: index, style: LabelStyle::None, prefix: sheet.label.clone(), first: 1 });
        let style = |kind: ChangeKind| Style { color: colour(kind), width: 1.5, ..Style::default() };
        let mut list: Vec<NewAnnotation> = sheet
            .changes
            .iter()
            .take(MAX_COMMENTS)
            .map(|c| NewAnnotation {
                page: index,
                shape: Shape::Rectangle { rect: to_pdf(c.rect, h, 3.0) },
                style: style(c.kind),
                contents: c.summary(),
                author: AUTHOR.into(),
            })
            .collect();
        let whole = |kind: ChangeKind, text: &str| NewAnnotation {
            page: index,
            shape: Shape::Rectangle { rect: [12.0, 12.0, (w - 12.0).max(13.0), (h - 12.0).max(13.0)] },
            style: Style { width: 4.0, ..style(kind) },
            contents: text.into(),
            author: AUTHOR.into(),
        };
        match (sheet.old, sheet.new) {
            (None, Some(_)) => list.push(whole(ChangeKind::Added, "Sheet only in the new set")),
            (Some(_), None) => list.push(whole(ChangeKind::Removed, "Sheet only in the old set")),
            _ => {}
        }
        notes.push((index, h, list));
    }
    let count = i64::try_from(kids.len()).map_err(|_| "too many sheets")?;
    dst.update_dict(tree, |d| {
        d.set(b"Kids".to_vec(), Object::Array(kids));
        d.set(b"Count".to_vec(), Object::Int(count));
    })
    .map_err(|e| e.to_string())?;
    pdfcraft_organize::set_page_label_ranges(&mut dst, &labels).map_err(|e| e.to_string())?;
    let mut n = 0usize;
    for (_, _, list) in notes {
        for note in list {
            n += 1;
            let meta = Meta { date: None, id: format!("atlas-compare-{n}") };
            pdfcraft_annot::add_annotation(&mut dst, &note, &meta).map_err(|e| e.to_string())?;
        }
    }
    let mut info = Dict::new();
    info.set(b"Title".to_vec(), PdfString::text(AUTHOR));
    let info = dst.add(Object::Dict(info));
    dst.trailer_mut().set(b"Info".to_vec(), Object::Ref(info));
    pdfcraft_cos::write_full(&dst, &SaveOptions::default()).map_err(|e| e.to_string())
}
