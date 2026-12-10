//! Atlas fork: comparing two issues of a drawing set, so an agent can say what changed on the
//! panel schedules and risers of a reissue. Geometry is in display points (origin at the top-left
//! of the page as shown); pages are 1-based.

use pdfcraft_atlas::drawing_compare::ChangeKind;
use pdfcraft_atlas::drawing_compare::run::{self, Options, Source};
use serde_json::{Value, json};

use crate::tools::ToolDef;
use crate::{Args, Automation, Result, ToolError, failed};

fn source(d: &pdfcraft_engine::Document) -> Source {
    Source { bytes: d.bytes.clone(), password: d.password.clone() }
}

impl Automation {
    pub(crate) fn drawing_compare(&mut self, a: &Args) -> Result<Value> {
        let new = self.doc(a)?;
        let other = a.int("other")?;
        let old = u64::try_from(other)
            .ok()
            .and_then(|o| self.session.get(pdfcraft_engine::DocId(o)))
            .ok_or_else(|| ToolError::InvalidArgs(format!("no open document {other}")))?;
        let (old_src, new_src, new_name) = (source(old), source(new), new.name.clone());
        // Checked before the work, and refused whether or not an overlay comes of it.
        let target = a.opt_str("out")?.map(|path| self.resolve(path, true)).transpose()?;
        let options = Options { changed_only: a.opt_bool("changed_only")?.unwrap_or(true) };
        let limit = usize::try_from(a.opt_int("limit")?.unwrap_or(500).max(0)).unwrap_or(usize::MAX);
        let outcome = run::compare(&old_src, &new_src, options, &mut |_, _| true).map_err(failed)?;
        let r1 = |r: &[f32; 4]| r.map(|v| (f64::from(v) * 10.0).round() / 10.0);
        let mut listed = 0usize;
        let mut changes = Vec::new();
        for s in &outcome.sheets {
            for c in &s.changes {
                if listed >= limit {
                    break;
                }
                listed += 1;
                changes.push(json!({
                    "sheet": s.sheet,
                    "page": s.new_page.map(|p| p + 1),
                    "overlay_page": s.overlay_page.map(|p| p + 1),
                    "kind": c.kind,
                    "old_text": c.old_text,
                    "new_text": c.new_text,
                    "rect": r1(&c.rect),
                }));
            }
        }
        let sheets: Vec<Value> = outcome
            .sheets
            .iter()
            .map(|s| {
                json!({
                    "sheet": s.sheet,
                    "old_page": s.old_page.map(|p| p + 1),
                    "new_page": s.new_page.map(|p| p + 1),
                    "overlay_page": s.overlay_page.map(|p| p + 1),
                    "shift": s.shift.map(|v| (f64::from(v) * 10.0).round() / 10.0),
                    "changed": s.count(ChangeKind::Changed),
                    "added": s.count(ChangeKind::Added),
                    "removed": s.count(ChangeKind::Removed),
                    "graphic": s.count(ChangeKind::Graphic),
                })
            })
            .collect();
        let mut out = json!({
            "sheets": sheets,
            "changed_sheets": outcome.changed_sheets(),
            "changes_total": outcome.changes(),
            "changes": changes,
            "truncated": outcome.changes() > listed,
        });
        if let Some(bytes) = outcome.overlay {
            if let Some(target) = target {
                crate::write_atomic(&target, &bytes)?;
                out["path"] = json!(target);
            }
            if a.opt_bool("open")?.unwrap_or(true) {
                let name = format!("Compare - {}", new_name);
                let id = self.session.open(name, None, std::sync::Arc::new(bytes), None).map_err(failed)?;
                out["overlay"] = json!(id.0);
            }
        }
        Ok(out)
    }
}

/// The drawing compare tool, appended to the tool table.
pub(crate) fn tools() -> Vec<ToolDef> {
    let input_schema = json!({
        "type": "object",
        "properties": {
            "doc": { "type": "integer", "minimum": 1, "description": "The newer issue of the set (from doc_open)." },
            "other": { "type": "integer", "minimum": 1, "description": "The older issue of the set (from doc_open)." },
            "changed_only": { "type": "boolean", "description": "Put only sheets that changed in the overlay (default true)." },
            "open": { "type": "boolean", "description": "Open the overlay as a new document and return its id as overlay (default true)." },
            "out": { "type": "string", "description": "Also write the overlay PDF to this path (relative to --root when set); nothing is written when no sheet is in the overlay." },
            "limit": { "type": "integer", "minimum": 0, "description": "List at most this many changes (default 500); the sheet counts always cover every change." },
        },
        "required": ["doc", "other"],
        "additionalProperties": false,
    });
    vec![ToolDef {
        name: "drawing_compare",
        title: "Compare drawing sets",
        description: "Compare two issues of a drawing set sheet by sheet. Sheets pair by the sheet number in their title block (E-601, E-603.00), so added, dropped and reordered sheets are found; each pair is lined up even when the reissue moved the drawing on the page. Text is matched by position, not reading order, and a text change counts only where the ink changed, so a reissue from other PDF software does not report every word. Returns per-sheet counts (changed, added, removed text and graphic areas), each change with its old and new text and rectangle, and an overlay PDF: one page per sheet with old-only ink red, new-only ink blue and shared ink black, every change a rectangle comment.",
        input_schema,
        read_only: false,
        destructive: false,
        command: None,
    }]
}
