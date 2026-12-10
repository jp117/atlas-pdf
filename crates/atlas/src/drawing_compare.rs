//! Compare two issues of a drawing set: pair the sheets by sheet number, line each pair up, and
//! find what changed between them.
//!
//! A reissued set often comes out of different PDF software, which writes the same sheet's text
//! in a different order and puts the page origin somewhere else. A word-by-word diff in reading
//! order reports most of such a sheet as changed. Here a word only counts as changed when no word
//! with the same text sits at the same spot on the other issue, and only when the ink there
//! changed too, so the list holds what a reader would see.
//!
//! Everything works in view space: points, y down from the top-left corner of the page as shown.
//! [`run`] renders the pages and builds the overlay; this module is the pure logic.

pub mod overlay;
pub mod run;

use std::collections::HashMap;

/// A word on a sheet, in view space.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    /// [x0, y0, x1, y1], y down.
    pub rect: [f32; 4],
}

impl Word {
    fn height(&self) -> f32 {
        (self.rect[3] - self.rect[1]).abs()
    }

    fn centre(&self) -> [f32; 2] {
        [(self.rect[0] + self.rect[2]) / 2.0, (self.rect[1] + self.rect[3]) / 2.0]
    }
}

/// A page rendered in gray, `scale` pixels per point: 0 is full ink, 255 bare paper.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gray {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub px: Vec<u8>,
}

/// Darker than this is ink. Anti-aliased edges lighter than it are left out, so a line drawn a
/// fraction of a pixel over does not count as a change.
const INK: u8 = 192;

/// Darker than this is a visible mark. A pixel only counts as changed when it is ink on one page
/// and the other shows no mark near it, so a faint hairline that renders just past [`INK`] on
/// one page and just short of it on the other is not a change.
const MARK: u8 = 240;

impl Gray {
    fn darker(&self, x: i64, y: i64, than: u8) -> bool {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return false;
        }
        let i = usize::try_from(y * i64::from(self.width) + x).unwrap_or(usize::MAX);
        self.px.get(i).is_some_and(|p| *p < than)
    }

    fn ink(&self, x: i64, y: i64) -> bool {
        self.darker(x, y, INK)
    }

    /// Whether the buffer holds the pixels its size says.
    fn whole(&self) -> bool {
        u64::from(self.width) * u64::from(self.height) <= self.px.len() as u64 && self.width > 0 && self.height > 0
    }
}

// ── sheet numbers ───────────────────────────────────────────────────────────────────────────

/// Whether `s` reads as a sheet number: a discipline of one to three letters, an optional `-` or
/// `.`, then a number that may carry decimals and one closing letter (`E-603.00`, `E601`,
/// `FA-101`, `A1.1`, `M-401A`).
pub fn looks_like_sheet_number(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() > 14 {
        return false;
    }
    let letters = b.iter().take_while(|c| c.is_ascii_uppercase()).count();
    if !(1..=3).contains(&letters) {
        return false;
    }
    let mut rest = &b[letters..];
    if let [b'-' | b'.', tail @ ..] = rest {
        rest = tail;
    }
    if !rest.first().is_some_and(u8::is_ascii_digit) {
        return false;
    }
    let rest = match rest {
        [head @ .., last] if last.is_ascii_uppercase() => head,
        _ => rest,
    };
    let digits = rest.iter().filter(|c| c.is_ascii_digit()).count();
    let dots = rest.iter().filter(|c| **c == b'.').count();
    rest.iter().all(|c| c.is_ascii_digit() || *c == b'.') && (1..=6).contains(&digits) && dots <= 2 && rest.last() != Some(&b'.')
}

/// The form two sheet numbers are compared in: no `-` or spaces, and no trailing zero decimals,
/// so `E-603.00` and `E603` are the same sheet.
pub fn normalise_sheet_number(s: &str) -> String {
    let mut out: String = s.chars().filter(|c| !matches!(c, '-' | ' ')).collect::<String>().to_ascii_uppercase();
    // Only the last part is decimals: `E601.1` keeps its point, `E601.10` becomes `E601.1`.
    if let Some(dot) = out.rfind('.')
        && out[dot + 1..].bytes().all(|c| c.is_ascii_digit())
    {
        while out.ends_with('0') && out.len() > dot + 1 {
            out.pop();
        }
        if out.ends_with('.') {
            out.pop();
        }
    }
    out
}

/// The sheet number of a page: the largest word that reads as one, preferring the title block
/// (the right quarter or the bottom fifth of the sheet, where title blocks sit). Of words about as
/// large, the one furthest down and right wins.
pub fn sheet_number(words: &[Word], page: [f32; 2]) -> Option<String> {
    let [w, h] = page;
    let in_title_block = |r: &[f32; 4]| r[0] >= w * 0.75 || r[1] >= h * 0.8;
    let candidates = words.iter().filter(|word| looks_like_sheet_number(word.text.trim_end_matches([',', ';', ':'])));
    let titled: Vec<&Word> = candidates.clone().filter(|word| in_title_block(&word.rect)).collect();
    let chosen = if titled.is_empty() { largest(candidates) } else { largest(titled.into_iter()) };
    chosen.map(|word| word.text.trim_end_matches([',', ';', ':']).to_owned())
}

/// The largest of `words`; of words about as large, the one furthest down and right.
fn largest<'a>(words: impl Iterator<Item = &'a Word>) -> Option<&'a Word> {
    words.fold(None, |best, word| match best {
        None => Some(word),
        Some(b) => {
            let (hw, hb) = (word.height(), b.height());
            let larger = hw > hb * 1.05;
            let as_large = hw >= hb * 0.95;
            let further = word.rect[2] + word.rect[3] > b.rect[2] + b.rect[3];
            if larger || (as_large && further) { Some(word) } else { Some(b) }
        }
    })
}

/// One sheet of the comparison: its page in each issue (0-based), or `None` where the sheet is
/// only in the other one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub old: Option<usize>,
    pub new: Option<usize>,
}

/// Pair the pages of two issues by sheet number. A sheet number found once in each issue pairs
/// its pages wherever they are; pages without one (or with one that repeats) pair by position
/// when the same position is unpaired in both. The pairs follow the new issue's order, then the
/// sheets only the old issue has.
pub fn pair_sheets(old: &[Option<String>], new: &[Option<String>]) -> Vec<Pair> {
    let unique = |side: &[Option<String>]| {
        let mut seen: HashMap<String, Option<usize>> = HashMap::new();
        for (i, s) in side.iter().enumerate() {
            if let Some(s) = s {
                seen.entry(normalise_sheet_number(s)).and_modify(|e| *e = None).or_insert(Some(i));
            }
        }
        seen.into_iter().filter_map(|(k, v)| v.map(|i| (k, i))).collect::<HashMap<_, _>>()
    };
    let (old_keys, new_keys) = (unique(old), unique(new));
    let key_of = |keys: &HashMap<String, usize>, side: &[Option<String>], i: usize| {
        side.get(i).cloned().flatten().map(|s| normalise_sheet_number(&s)).filter(|k| keys.get(k) == Some(&i))
    };
    let mut old_of_new: Vec<Option<usize>> = vec![None; new.len()];
    let mut taken = vec![false; old.len()];
    for (i, slot) in old_of_new.iter_mut().enumerate() {
        if let Some(j) = key_of(&new_keys, new, i).and_then(|k| old_keys.get(&k).copied()) {
            *slot = Some(j);
            taken[j] = true;
        }
    }
    // Pages that no sheet number pairs: by position, unless both carry a sheet number of their own
    // (then they are different sheets).
    for (i, slot) in old_of_new.iter_mut().enumerate() {
        if slot.is_some() || i >= old.len() || taken[i] {
            continue;
        }
        let both_named = key_of(&new_keys, new, i).is_some() && key_of(&old_keys, old, i).is_some();
        if !both_named {
            *slot = Some(i);
            taken[i] = true;
        }
    }
    let mut pairs: Vec<Pair> = old_of_new.iter().enumerate().map(|(i, o)| Pair { old: *o, new: Some(i) }).collect();
    pairs.extend(taken.iter().enumerate().filter(|(_, t)| !**t).map(|(j, _)| Pair { old: Some(j), new: None }));
    pairs
}

// ── changes ─────────────────────────────────────────────────────────────────────────────────

/// What kind of change a [`Change`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// Text at one spot reads differently.
    Changed,
    /// Text only the new issue has.
    Added,
    /// Text only the old issue has.
    Removed,
    /// Linework or other drawing that changed with no text change there.
    Graphic,
}

impl ChangeKind {
    pub fn label(self) -> &'static str {
        match self {
            ChangeKind::Changed => "Changed",
            ChangeKind::Added => "Added",
            ChangeKind::Removed => "Removed",
            ChangeKind::Graphic => "Drawing changed",
        }
    }
}

/// One change on a sheet.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Change {
    pub kind: ChangeKind,
    /// Where, in the new issue's view space (for a removal: where the old text sat, moved by
    /// the shift that lines the sheets up).
    pub rect: [f32; 4],
    pub old_text: String,
    pub new_text: String,
}

impl Change {
    /// The change in a line, for a comment and the list.
    pub fn summary(&self) -> String {
        match self.kind {
            ChangeKind::Changed => format!("Changed: \"{}\" to \"{}\"", self.old_text, self.new_text),
            ChangeKind::Added => format!("Added: \"{}\"", self.new_text),
            ChangeKind::Removed => format!("Removed: \"{}\"", self.old_text),
            ChangeKind::Graphic => "Drawing changed".to_owned(),
        }
    }
}

fn moved(r: [f32; 4], by: [f32; 2]) -> [f32; 4] {
    [r[0] + by[0], r[1] + by[1], r[2] + by[0], r[3] + by[1]]
}

fn grown(r: [f32; 4], by: f32) -> [f32; 4] {
    [r[0] - by, r[1] - by, r[2] + by, r[3] + by]
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn intersects(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

fn overlap_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let w = a[2].min(b[2]) - a[0].max(b[0]);
    let h = a[3].min(b[3]) - a[1].max(b[1]);
    if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
}

/// Which words of each issue have no word of the same text at the same spot on the other.
/// `shift` moves the old issue onto the new. Returns the unmatched (old, new) indexes.
pub fn unmatched_words(old: &[Word], new: &[Word], shift: [f32; 2]) -> (Vec<usize>, Vec<usize>) {
    let mut by_text: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, w) in new.iter().enumerate() {
        by_text.entry(w.text.as_str()).or_default().push(i);
    }
    // Candidate pairs within reach, nearest first, so a repeated word ("20", "A") takes the copy
    // at its own spot rather than the first one found.
    let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
    for (i, w) in old.iter().enumerate() {
        let Some(same) = by_text.get(w.text.as_str()) else { continue };
        let [cx, cy] = w.centre();
        let (cx, cy) = (cx + shift[0], cy + shift[1]);
        for &j in same {
            let v = &new[j];
            // Across, a word may drift by a share of its width too: two programs can set the
            // same line with slightly different letter spacing.
            let h = w.height().min(v.height());
            let down = (h * 0.6).max(2.0);
            let across = down.max((w.rect[2] - w.rect[0]).abs().min((v.rect[2] - v.rect[0]).abs()) * 0.3);
            let [nx, ny] = v.centre();
            if (nx - cx).abs() <= across && (ny - cy).abs() <= down {
                let d = ((nx - cx).powi(2) + (ny - cy).powi(2)).sqrt();
                pairs.push((d, i, j));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut old_used, mut new_used) = (vec![false; old.len()], vec![false; new.len()]);
    for (_, i, j) in pairs {
        if !old_used[i] && !new_used[j] {
            old_used[i] = true;
            new_used[j] = true;
        }
    }
    let left = |used: Vec<bool>| used.iter().enumerate().filter(|(_, u)| !**u).map(|(i, _)| i).collect();
    (left(old_used), left(new_used))
}

/// A run of words on one line: what a changed cell or label reads.
#[derive(Clone, Debug, PartialEq)]
struct Phrase {
    text: String,
    rect: [f32; 4],
}

/// Join words that sit on one line with no more than a wide space between them.
fn phrases(words: &[&Word], shift: [f32; 2]) -> Vec<Phrase> {
    let mut sorted: Vec<&Word> = words.to_vec();
    sorted.sort_by(|a, b| a.centre()[1].total_cmp(&b.centre()[1]).then(a.rect[0].total_cmp(&b.rect[0])));
    let mut out: Vec<(Phrase, f32)> = Vec::new();
    for w in sorted {
        let rect = moved(w.rect, shift);
        let h = w.height().max(0.5);
        let cy = (rect[1] + rect[3]) / 2.0;
        // Lines are found in order, so the words of a line are usually the last few phrases.
        let joined = out.iter_mut().rev().take(8).find(|(p, ph)| {
            let pcy = (p.rect[1] + p.rect[3]) / 2.0;
            let same_line = (pcy - cy).abs() <= h.min(*ph) * 0.5;
            let gap = rect[0] - p.rect[2];
            same_line && gap <= h.max(*ph) * 1.2 && gap >= -h
        });
        match joined {
            Some((p, ph)) => {
                p.text.push(' ');
                p.text.push_str(&w.text);
                p.rect = union(p.rect, rect);
                *ph = ph.max(h);
            }
            None => out.push((Phrase { text: w.text.clone(), rect }, h)),
        }
    }
    out.into_iter().map(|(p, _)| p).collect()
}

fn squeezed(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The text changes between two issues of a sheet: the words with no twin at the same spot,
/// joined into phrases, and a removed phrase that sits where an added one does paired as a
/// change. `shift` moves the old issue onto the new.
pub fn text_changes(old: &[Word], new: &[Word], shift: [f32; 2]) -> Vec<Change> {
    let (lost, gained) = unmatched_words(old, new, shift);
    changes_of(old, new, &lost, &gained, shift).0
}

/// Phrases that read the same on both issues but moved together with at least two others by the
/// same offset: a block of notes pushed down a line, not a change to what it says. Returns the
/// remaining (removed, added) phrases and the boxes of the moved ones, on both issues.
fn without_moved_blocks(removed: Vec<Phrase>, added: Vec<Phrase>) -> (Vec<Phrase>, Vec<Phrase>, Vec<[f32; 4]>) {
    /// Offsets within this many points count as one.
    const SAME: f32 = 1.0;
    /// A block moves no further than this.
    const REACH: f32 = 400.0;
    let offset = |r: &Phrase, a: &Phrase| [a.rect[0] - r.rect[0], a.rect[1] - r.rect[1]];
    let mut candidates: Vec<(usize, usize, [f32; 2])> = Vec::new();
    for (j, a) in added.iter().enumerate() {
        let text = squeezed(&a.text);
        for (i, r) in removed.iter().enumerate() {
            let d = offset(r, a);
            if d[0].abs().max(d[1].abs()) <= REACH && squeezed(&r.text) == text {
                candidates.push((i, j, d));
            }
        }
    }
    let shared = |d: [f32; 2]| candidates.iter().filter(|(_, _, e)| (e[0] - d[0]).abs() <= SAME && (e[1] - d[1]).abs() <= SAME).count();
    let (mut gone_r, mut gone_a) = (vec![false; removed.len()], vec![false; added.len()]);
    let mut moved = Vec::new();
    for &(i, j, d) in &candidates {
        if !gone_r[i] && !gone_a[j] && shared(d) >= 3 {
            gone_r[i] = true;
            gone_a[j] = true;
            moved.push(removed[i].rect);
            moved.push(added[j].rect);
        }
    }
    let keep = |v: Vec<Phrase>, gone: &[bool]| v.into_iter().zip(gone).filter(|(_, g)| !**g).map(|(p, _)| p).collect();
    (keep(removed, &gone_r), keep(added, &gone_a), moved)
}

/// [`text_changes`] from the unmatched words.
fn changes_of(old: &[Word], new: &[Word], lost: &[usize], gained: &[usize], shift: [f32; 2]) -> (Vec<Change>, Vec<[f32; 4]>) {
    let lost: Vec<&Word> = lost.iter().filter_map(|i| old.get(*i)).collect();
    let gained: Vec<&Word> = gained.iter().filter_map(|i| new.get(*i)).collect();
    let removed = phrases(&lost, shift);
    let added = phrases(&gained, [0.0, 0.0]);
    let (removed, added, moved) = without_moved_blocks(removed, added);
    let mut paired = vec![false; removed.len()];
    let mut out = Vec::new();
    for a in added {
        let h = (a.rect[3] - a.rect[1]).abs().max(1.0);
        let reach = grown(a.rect, h * 0.5);
        let best = removed
            .iter()
            .enumerate()
            .filter(|(i, r)| !paired[*i] && intersects(reach, r.rect))
            .max_by(|(_, x), (_, y)| overlap_area(reach, x.rect).total_cmp(&overlap_area(reach, y.rect)))
            .map(|(i, _)| i);
        match best.and_then(|i| removed.get(i).map(|r| (i, r))) {
            // The same words, moved: not a change of what the sheet says.
            Some((i, r)) if squeezed(&r.text) == squeezed(&a.text) => paired[i] = true,
            Some((i, r)) => {
                paired[i] = true;
                out.push(Change { kind: ChangeKind::Changed, rect: union(a.rect, r.rect), old_text: r.text.clone(), new_text: a.text });
            }
            None => out.push(Change { kind: ChangeKind::Added, rect: a.rect, old_text: String::new(), new_text: a.text }),
        }
    }
    for (r, _) in removed.into_iter().zip(&paired).filter(|(_, p)| !**p) {
        out.push(Change { kind: ChangeKind::Removed, rect: r.rect, old_text: r.text, new_text: String::new() });
    }
    (out, moved)
}

// ── ink ─────────────────────────────────────────────────────────────────────────────────────

/// How many ink pixels of each column and row.
fn profiles(g: &Gray) -> (Vec<u32>, Vec<u32>) {
    let (w, h) = (g.width as usize, g.height as usize);
    let (mut cols, mut rows) = (vec![0u32; w], vec![0u32; h]);
    for (y, row) in g.px.chunks(w.max(1)).take(h).enumerate() {
        for (x, p) in row.iter().enumerate() {
            if *p < INK {
                cols[x] += 1;
                rows[y] += 1;
            }
        }
    }
    (cols, rows)
}

/// The offset of `b`'s profile against `a`'s, within `max`, where they agree most.
fn best_offset(a: &[u32], b: &[u32], max: i64) -> i64 {
    let score = |d: i64| -> u64 {
        a.iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let j = usize::try_from(i as i64 + d).ok()?;
                b.get(j).map(|w| u64::from((*v).min(*w)))
            })
            .sum()
    };
    let mut best = (score(0), 0);
    for d in (-max..=max).filter(|d| *d != 0) {
        let s = score(d);
        if s > best.0 {
            best = (s, d);
        }
    }
    best.1
}

/// Ink pixels the two pages share with `old` moved by `shift` pixels, on every `step`th pixel.
fn shared_ink(old: &Gray, new: &Gray, shift: (i64, i64), step: usize) -> u64 {
    let mut n = 0;
    for y in (0..i64::from(new.height)).step_by(step) {
        for x in (0..i64::from(new.width)).step_by(step) {
            if new.ink(x, y) && old.ink(x - shift.0, y - shift.1) {
                n += 1;
            }
        }
    }
    n
}

/// The shift, in pixels, that lines `old` up with `new` (a reissue can move a sheet's drawing on
/// the page), searched up to `max` pixels each way. Zero unless a shift lines up more ink.
pub fn estimate_shift(old: &Gray, new: &Gray, max: u32) -> (i64, i64) {
    if !old.whole() || !new.whole() {
        return (0, 0);
    }
    let ((oc, or), (nc, nr)) = (profiles(old), profiles(new));
    let max = i64::from(max);
    let (dx, dy) = (best_offset(&oc, &nc, max), best_offset(&or, &nr, max));
    let mut best = ((0, 0), shared_ink(old, new, (0, 0), 2));
    for cand in [(dx, dy), (dx, 0), (0, dy)] {
        if cand == (0, 0) {
            continue;
        }
        let s = shared_ink(old, new, cand, 2);
        // A clear gain only: a page that matches at no shift stays put.
        if s > best.1 + best.1 / 50 {
            best = (cand, s);
        }
    }
    best.0
}

/// Where the ink of two issues differs, in cells of [`Differences::CELL`] pixels of the new page.
#[derive(Clone, Debug, PartialEq)]
pub struct Differences {
    cols: u32,
    rows: u32,
    /// Pixels per point.
    scale: f32,
    /// Changed pixels in each cell, a pixel of jitter and faint marks allowed for: changed
    /// drawing.
    counts: Vec<u16>,
    /// Pixels in each cell that are ink on one page and not on the other: where text changed,
    /// a digit replaced by another of the same width has few pixels with nothing near them.
    strict: Vec<u16>,
}

impl Differences {
    pub const CELL: u32 = 4;

    /// Compare `old`, moved by `shift` pixels, with `new`. A pixel has changed when it is ink on
    /// one page and no ink lies within one pixel of it on the other.
    pub fn of(old: &Gray, new: &Gray, shift: (i64, i64)) -> Differences {
        let scale = if new.scale > 0.0 { new.scale } else { 1.0 };
        if !old.whole() || !new.whole() {
            return Differences { cols: 0, rows: 0, scale, counts: Vec::new(), strict: Vec::new() };
        }
        let (cols, rows) = (new.width.div_ceil(Self::CELL), new.height.div_ceil(Self::CELL));
        let mut counts = vec![0u16; (cols as usize) * (rows as usize)];
        let mut strict = counts.clone();
        let near = |g: &Gray, x: i64, y: i64| (-1..=1).any(|dy| (-1..=1).any(|dx| g.darker(x + dx, y + dy, MARK)));
        for y in 0..i64::from(new.height) {
            for x in 0..i64::from(new.width) {
                let (ox, oy) = (x - shift.0, y - shift.1);
                let (n, o) = (new.ink(x, y), old.ink(ox, oy));
                if n == o {
                    continue;
                }
                let c = (y as u32 / Self::CELL) as usize * cols as usize + (x as u32 / Self::CELL) as usize;
                if let Some(v) = strict.get_mut(c) {
                    *v = v.saturating_add(1);
                }
                let changed = if n { !near(old, ox, oy) } else { !near(new, x, y) };
                if let Some(v) = counts.get_mut(c).filter(|_| changed) {
                    *v = v.saturating_add(1);
                }
            }
        }
        Differences { cols, rows, scale, counts, strict }
    }

    fn cell_rect(&self, cx: u32, cy: u32) -> [f32; 4] {
        let s = Self::CELL as f32 / self.scale;
        [cx as f32 * s, cy as f32 * s, (cx + 1) as f32 * s, (cy + 1) as f32 * s]
    }

    /// The cells `rect` (view points) touches, as indexes into `counts`.
    fn cells_in(&self, rect: [f32; 4]) -> impl Iterator<Item = usize> + use<> {
        let per = self.scale / Self::CELL as f32;
        let last = |n: u32| n.saturating_sub(1);
        let clamp = |v: f32, n: u32| (v * per).floor().clamp(0.0, last(n) as f32) as u32;
        let (x0, x1) = (clamp(rect[0].min(rect[2]), self.cols), clamp(rect[0].max(rect[2]), self.cols));
        let (y0, y1) = (clamp(rect[1].min(rect[3]), self.rows), clamp(rect[1].max(rect[3]), self.rows));
        let (lo, hi) = (rect[0].min(rect[2]) * per, rect[0].max(rect[2]) * per);
        let (top, bottom) = (rect[1].min(rect[3]) * per, rect[1].max(rect[3]) * per);
        let off = hi < 0.0 || bottom < 0.0 || lo >= self.cols as f32 || top >= self.rows as f32;
        let (cols, empty) = (self.cols, self.counts.is_empty() || off);
        (y0..=y1).filter(move |_| !empty).flat_map(move |cy| (x0..=x1).map(move |cx| (cy * cols + cx) as usize))
    }

    /// Pixels inside `rect` (view points) that are ink on one page only, with no allowance for
    /// jitter: whether text there drew anything different.
    pub fn changed_in(&self, rect: [f32; 4]) -> u32 {
        self.cells_in(rect).map(|c| u32::from(self.strict.get(c).copied().unwrap_or(0))).fold(0, u32::saturating_add)
    }

    /// Forget the changed drawing inside `rect` (view points).
    pub fn clear(&mut self, rect: [f32; 4]) {
        for c in self.cells_in(rect) {
            if let Some(v) = self.counts.get_mut(c) {
                *v = 0;
            }
        }
    }

    /// Changed areas as view-space boxes: neighbouring changed cells (a gap of up to two cells
    /// bridged) join into one, and areas of fewer than `min_pixels` changed pixels are dropped.
    pub fn regions(&self, min_pixels: u32) -> Vec<[f32; 4]> {
        let (gw, gh) = (i64::from(self.cols), i64::from(self.rows));
        let mut seen = vec![false; self.counts.len()];
        let mut out = Vec::new();
        for start in 0..self.counts.len() {
            if self.counts[start] == 0 || seen[start] {
                continue;
            }
            seen[start] = true;
            let mut stack = vec![start];
            let mut total = 0u32;
            let mut rect: Option<[f32; 4]> = None;
            while let Some(c) = stack.pop() {
                let (cx, cy) = ((c as i64) % gw, (c as i64) / gw);
                total = total.saturating_add(u32::from(self.counts[c]));
                let r = self.cell_rect(cx as u32, cy as u32);
                rect = Some(rect.map_or(r, |q| union(q, r)));
                for dy in -3..=3 {
                    for dx in -3..=3 {
                        let (nx, ny) = (cx + dx, cy + dy);
                        if nx < 0 || ny < 0 || nx >= gw || ny >= gh {
                            continue;
                        }
                        let n = (ny * gw + nx) as usize;
                        if self.counts[n] > 0 && !seen[n] {
                            seen[n] = true;
                            stack.push(n);
                        }
                    }
                }
            }
            if let Some(r) = rect.filter(|_| total >= min_pixels) {
                out.push(r);
            }
        }
        out
    }
}

/// Join added (or removed) text that sits on one row a few columns apart into one change, so a
/// schedule row added or dropped whole reads as one: `540 | RECS - VESTIBULE | 1 | 20 A`.
fn join_rows(changes: Vec<Change>) -> Vec<Change> {
    let mut out: Vec<Change> = Vec::with_capacity(changes.len());
    let mut sorted = changes;
    sorted.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]).then(a.rect[0].total_cmp(&b.rect[0])));
    for c in sorted {
        let h = (c.rect[3] - c.rect[1]).abs().max(1.0);
        let cy = (c.rect[1] + c.rect[3]) / 2.0;
        let joins = |p: &Change| {
            let ph = (p.rect[3] - p.rect[1]).abs().max(1.0);
            let same_row = ((p.rect[1] + p.rect[3]) / 2.0 - cy).abs() <= h.min(ph) * 0.5 && (h - ph).abs() <= h.max(ph) * 0.3;
            let gap = c.rect[0] - p.rect[2];
            p.kind == c.kind && matches!(c.kind, ChangeKind::Added | ChangeKind::Removed) && same_row && gap >= -h && gap <= h * 12.0
        };
        match out.iter_mut().rev().take(16).find(|p| joins(p)) {
            Some(p) => {
                for (into, from) in [(&mut p.old_text, &c.old_text), (&mut p.new_text, &c.new_text)] {
                    if !from.is_empty() {
                        into.push_str(" | ");
                        into.push_str(from);
                    }
                }
                p.rect = union(p.rect, c.rect);
            }
            None => out.push(c),
        }
    }
    out
}

/// Fewer changed pixels than this is noise (a dot of anti-aliasing), not a change.
const MIN_REGION_PIXELS: u32 = 6;

/// Every change on a sheet: the text changes that show (a change whose words drew the same ink,
/// such as text written in another order, is dropped), then the changed areas of drawing that no
/// text change covers.
pub fn sheet_changes(old_words: &[Word], new_words: &[Word], diff: &Differences, shift: [f32; 2]) -> Vec<Change> {
    let (lost, gained) = unmatched_words(old_words, new_words, shift);
    let (found, blocks) = changes_of(old_words, new_words, &lost, &gained, shift);
    let mut out: Vec<Change> = found.into_iter().filter(|c| diff.changed_in(grown(c.rect, 1.0)) > 0).collect();
    // Ink that differs inside words both issues have at the same spot is the same text set a
    // little differently (another program's letter spacing or font), not a change to the drawing.
    let mut drawing = diff.clone();
    let kept = |all: usize, gone: &[usize]| {
        let mut keep = vec![true; all];
        for i in gone {
            if let Some(k) = keep.get_mut(*i) {
                *k = false;
            }
        }
        keep
    };
    for (w, _) in old_words.iter().zip(kept(old_words.len(), &lost)).filter(|(_, k)| *k) {
        drawing.clear(grown(moved(w.rect, shift), 1.0));
    }
    for (w, _) in new_words.iter().zip(kept(new_words.len(), &gained)).filter(|(_, k)| *k) {
        drawing.clear(grown(w.rect, 1.0));
    }
    for r in blocks {
        drawing.clear(grown(r, 1.0));
    }
    out = join_rows(out);
    let covered: Vec<[f32; 4]> = out.iter().map(|c| grown(c.rect, 2.0)).collect();
    for r in drawing.regions(MIN_REGION_PIXELS) {
        if !covered.iter().any(|c| intersects(*c, r)) {
            out.push(Change { kind: ChangeKind::Graphic, rect: r, old_text: String::new(), new_text: String::new() });
        }
    }
    out.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]).then(a.rect[0].total_cmp(&b.rect[0])));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, x: f32, y: f32) -> Word {
        Word { text: text.into(), rect: [x, y, x + 6.0 * text.len() as f32, y + 10.0] }
    }

    #[test]
    fn sheet_numbers_are_recognised_and_compared_without_punctuation_or_zero_decimals() {
        for s in ["E-603.00", "E601", "FA-101", "A1.1", "M-401A", "E.1"] {
            assert!(looks_like_sheet_number(s), "{s}");
        }
        for s in ["N-PP-GA", "20A", "100%", "E-", "E-601.", "ELEC", "kVA", "#10", "E-1234567"] {
            assert!(!looks_like_sheet_number(s), "{s}");
        }
        assert_eq!(normalise_sheet_number("E-603.00"), normalise_sheet_number("E603"));
        assert_ne!(normalise_sheet_number("E-601.1"), normalise_sheet_number("E-601"));
        assert_eq!(normalise_sheet_number("e-601.10"), "E601.1");
    }

    #[test]
    fn the_title_block_number_beats_references_elsewhere_on_the_sheet() {
        let mut words = vec![word("E-601.00", 100.0, 100.0), word("E-200.00", 200.0, 300.0)];
        // The sheet's own number: large, in the bottom-right title block.
        words.push(Word { text: "E-603.00".into(), rect: [3300.0, 2500.0, 3420.0, 2540.0] });
        // A larger number outside the title block still loses to it.
        words.push(Word { text: "E-700".into(), rect: [500.0, 500.0, 800.0, 600.0] });
        assert_eq!(sheet_number(&words, [3456.0, 2592.0]).as_deref(), Some("E-603.00"));
        assert_eq!(sheet_number(&words[..2], [3456.0, 2592.0]).as_deref(), Some("E-200.00"), "the further down of two the same size");
        assert_eq!(sheet_number(&[word("NOTES", 0.0, 0.0)], [100.0, 100.0]), None);
    }

    #[test]
    fn sheets_pair_by_number_wherever_they_moved_to() {
        let s = |v: &[&str]| v.iter().map(|x| (!x.is_empty()).then(|| x.to_string())).collect::<Vec<_>>();
        // E-101 moved, E-102 was dropped, E-104 was added; the unnumbered cover pairs by position.
        let old = s(&["", "E-101", "E-102", "E-103"]);
        let new = s(&["", "E-103", "E101", "E-104"]);
        let pairs = pair_sheets(&old, &new);
        let p = |old, new| Pair { old, new };
        assert_eq!(pairs, [p(Some(0), Some(0)), p(Some(3), Some(1)), p(Some(1), Some(2)), p(None, Some(3)), p(Some(2), None)]);
    }

    #[test]
    fn text_written_in_another_order_or_shifted_is_unchanged() {
        let old = vec![word("PANEL", 10.0, 10.0), word("N-PP-GA", 60.0, 10.0), word("20", 10.0, 30.0), word("20", 10.0, 50.0)];
        let mut new: Vec<Word> = old
            .iter()
            .rev()
            .cloned()
            .map(|mut w| {
                w.rect = moved(w.rect, [20.0, -12.0]);
                w
            })
            .collect();
        assert!(text_changes(&old, &new, [20.0, -12.0]).is_empty());
        new.pop();
        assert!(!text_changes(&old, &new, [20.0, -12.0]).is_empty());
    }

    #[test]
    fn a_value_replaced_in_place_is_one_change_with_both_texts() {
        let old = vec![word("RECEPTACLES", 10.0, 10.0), word("44.640", 120.0, 10.0), word("kVA", 160.0, 10.0), word("1260", 10.0, 200.0)];
        let new = vec![word("RECEPTACLES", 10.0, 10.0), word("45.000", 120.0, 10.0), word("kVA", 160.0, 10.0), word("NEW", 10.0, 400.0)];
        let changes = text_changes(&old, &new, [0.0, 0.0]);
        let changed = changes.iter().find(|c| c.kind == ChangeKind::Changed).expect("a change");
        assert_eq!((changed.old_text.as_str(), changed.new_text.as_str()), ("44.640", "45.000"));
        assert!(changes.iter().any(|c| c.kind == ChangeKind::Added && c.new_text == "NEW"));
        assert!(changes.iter().any(|c| c.kind == ChangeKind::Removed && c.old_text == "1260"));
    }

    #[test]
    fn a_row_added_whole_is_one_change_and_rows_apart_are_not() {
        let changes = |texts: &[(&str, f32, f32)]| {
            texts
                .iter()
                .map(|(t, x, y)| Change {
                    kind: ChangeKind::Added,
                    rect: [*x, *y, x + 20.0, y + 10.0],
                    old_text: String::new(),
                    new_text: (*t).into(),
                })
                .collect()
        };
        let joined = join_rows(changes(&[("540", 10.0, 10.0), ("RECS", 60.0, 10.0), ("20 A", 120.0, 10.0), ("1080", 10.0, 40.0)]));
        assert_eq!(joined.iter().map(|c| c.new_text.as_str()).collect::<Vec<_>>(), ["540 | RECS | 20 A", "1080"]);
        let far = join_rows(changes(&[("540", 10.0, 10.0), ("RECS", 900.0, 10.0)]));
        assert_eq!(far.len(), 2);
    }

    #[test]
    fn a_block_of_notes_pushed_down_a_line_is_not_a_change_but_one_value_moved_is() {
        let notes = ["GENERAL NOTE:", "PROVIDE DISCONNECT", "REFER TO SPECS", "FIELD VERIFY"];
        let old: Vec<Word> = notes.iter().enumerate().flat_map(|(i, n)| words_at(n, 10.0, 100.0 + 12.0 * i as f32)).collect();
        let new: Vec<Word> = notes.iter().enumerate().flat_map(|(i, n)| words_at(n, 10.0, 112.0 + 12.0 * i as f32)).collect();
        assert!(text_changes(&old, &new, [0.0, 0.0]).is_empty(), "{:?}", text_changes(&old, &new, [0.0, 0.0]));
        // One load moved to another circuit's row is a change.
        let old = vec![word("1260", 10.0, 10.0)];
        let new = vec![word("1260", 10.0, 40.0)];
        assert_eq!(text_changes(&old, &new, [0.0, 0.0]).len(), 2);
    }

    /// The words of `text` from (x, y), spaced as [`word`] spaces them.
    fn words_at(text: &str, x: f32, y: f32) -> Vec<Word> {
        let mut x = x;
        text.split(' ')
            .map(|t| {
                let w = word(t, x, y);
                x = w.rect[2] + 4.0;
                w
            })
            .collect()
    }

    #[test]
    fn neighbouring_words_join_into_one_phrase() {
        let old: Vec<Word> = Vec::new();
        let new = vec![word("SPARE", 10.0, 10.0), word("CIRCUIT", 46.0, 10.0), word("ELSEWHERE", 300.0, 10.0)];
        let changes = text_changes(&old, &new, [0.0, 0.0]);
        assert!(changes.iter().any(|c| c.new_text == "SPARE CIRCUIT"), "{changes:?}");
        assert!(changes.iter().any(|c| c.new_text == "ELSEWHERE"));
    }

    fn page(w: u32, h: u32, boxes: &[[u32; 4]]) -> Gray {
        let mut px = vec![255u8; (w * h) as usize];
        for b in boxes {
            for y in b[1]..b[3] {
                for x in b[0]..b[2] {
                    px[(y * w + x) as usize] = 0;
                }
            }
        }
        Gray { width: w, height: h, scale: 1.0, px }
    }

    #[test]
    fn a_moved_drawing_is_lined_up_before_comparing() {
        let marks = [[10, 10, 60, 12], [10, 10, 12, 80], [40, 40, 90, 44], [70, 20, 72, 90]];
        let old = page(120, 120, &marks);
        let shifted: Vec<[u32; 4]> = marks.iter().map(|b| [b[0] + 7, b[1] + 4, b[2] + 7, b[3] + 4]).collect();
        let new = page(120, 120, &shifted);
        let shift = estimate_shift(&old, &new, 20);
        assert_eq!(shift, (7, 4));
        assert!(Differences::of(&old, &new, shift).regions(1).is_empty());
        assert!(!Differences::of(&old, &new, (0, 0)).regions(1).is_empty());
        assert_eq!(estimate_shift(&old, &old, 20), (0, 0));
    }

    #[test]
    fn changed_ink_is_found_where_it_changed_and_a_pixel_of_jitter_is_not() {
        let old = page(200, 200, &[[10, 10, 50, 14]]);
        let jitter = page(200, 200, &[[11, 10, 51, 14]]);
        assert!(Differences::of(&old, &jitter, (0, 0)).regions(MIN_REGION_PIXELS).is_empty());
        let new = page(200, 200, &[[10, 10, 50, 14], [120, 150, 160, 170]]);
        let d = Differences::of(&old, &new, (0, 0));
        let regions = d.regions(MIN_REGION_PIXELS);
        assert_eq!(regions.len(), 1);
        let r = regions[0];
        assert!(r[0] <= 120.0 && r[2] >= 160.0 && r[1] <= 150.0 && r[3] >= 170.0, "{r:?}");
        assert!(d.changed_in([0.0, 0.0, 60.0, 30.0]) == 0);
    }

    #[test]
    fn a_faint_line_on_both_pages_is_not_a_change_however_dark_it_renders() {
        let mut old = page(100, 100, &[]);
        let mut new = page(100, 100, &[]);
        for x in 10..90 {
            old.px[50 * 100 + x] = 200;
            new.px[50 * 100 + x] = 180;
        }
        assert!(Differences::of(&old, &new, (0, 0)).regions(1).is_empty());
        assert!(!Differences::of(&page(100, 100, &[]), &new, (0, 0)).regions(1).is_empty());
    }

    #[test]
    fn a_text_change_that_drew_the_same_ink_is_dropped_and_a_graphic_change_is_kept() {
        let old_words = vec![word("A", 10.0, 10.0)];
        let new_words = vec![word("B", 10.0, 10.0)];
        let same = page(200, 200, &[[10, 10, 16, 20]]);
        let d = Differences::of(&same, &same, (0, 0));
        assert!(sheet_changes(&old_words, &new_words, &d, [0.0, 0.0]).is_empty());
        let new = page(200, 200, &[[10, 10, 16, 20], [100, 100, 140, 104]]);
        let d = Differences::of(&same, &new, (0, 0));
        let changes = sheet_changes(&old_words, &old_words, &d, [0.0, 0.0]);
        assert_eq!(changes.iter().map(|c| c.kind).collect::<Vec<_>>(), [ChangeKind::Graphic]);
    }

    #[test]
    fn damaged_images_compare_as_nothing() {
        let bad = Gray { width: 1000, height: 1000, scale: 1.0, px: vec![0; 10] };
        let ok = page(10, 10, &[]);
        assert_eq!(estimate_shift(&bad, &ok, 5), (0, 0));
        assert!(Differences::of(&bad, &ok, (0, 0)).regions(1).is_empty());
    }
}
