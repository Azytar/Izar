//! Per-swapchain-image damage tracking for the WSI path (FINAL LIGHT M1).
//!
//! Every swapchain image is a separate target. A partial redraw may only use
//! `LOAD` on an image whose pixels are still the last presented frame, so the
//! journal remembers, per image, which generation of the terminal content it
//! holds and which rows changed since it was drawn.
//!
//! The journal owns one semantic guarantee: [`Update::Nothing`] means the
//! acquired image is already pixel-equivalent to the current visual state.
//!
//! Rules:
//! - A generation is *exact* when its content differs from the previous one
//!   only in rows the journal recorded. A transition carrying damage that is
//!   beyond what rows can express (palette or geometry changes) is
//!   *inexact*. Such a transition is recorded with
//!   [`DamageJournal::advance`]`(.., non_row = true)` and no image can claim
//!   pixel equivalence across it.
//! - An image acquired for the current generation with `valid == g` already
//!   contains the full content of `g`: nothing to draw.
//! - An image that was never drawn has no pixels worth preserving: full
//!   redraw with `old_layout = UNDEFINED`.
//! - Otherwise the image owes every row damaged since its generation, and a
//!   full redraw if any generation in between was inexact. Overlapping or
//!   touching bands coalesce, but disjoint bands stay disjoint so the caller
//!   can repaint each scissored band instead of their bounding rectangle;
//!   the journal is bounded, and an image whose history overflowed is
//!   redrawn in full.
//! - A swapchain recreation or format change resets the journal, so the next
//!   acquire is a full redraw.
//!
//! Inexactness is a property of the transition, not of the generation: once
//! an image is drawn for the target generation it is exact again, and later
//! exact transitions can still present it unchanged. Nothing is cleared
//! globally when one image is repaired; every image decides from its own
//! `valid` generation.

const HISTORY: usize = 16;

/// Cell uploads and overlays are independent. Keep row changes until an
/// image is acquired, even if the renderer prepares the grid several times.
#[derive(Default)]
pub(crate) struct PendingDamage {
    rows: Vec<bool>,
    cursor: Option<(u32, u32)>,
    selection: Option<(u32, u32)>,
    bands: Vec<DamageRows>,
}

impl PendingDamage {
    pub(crate) fn resize(&mut self, height: usize) {
        self.rows.resize(height, false);
        self.rows.fill(true);
        self.cursor = None;
        self.selection = None;
    }

    pub(crate) fn mark(&mut self, row: usize) {
        self.rows[row] = true;
    }

    /// Cursor indices and styles come from the same constants as the shader.
    /// Both the old and the new positions need paint, including blink-off.
    pub(crate) fn take(
        &mut self,
        cols: u32,
        cursor: Option<(u32, u32)>,
        selection: Option<(u32, u32)>,
    ) -> &[DamageRows] {
        if self.cursor != cursor {
            for (index, _) in [self.cursor, cursor].into_iter().flatten() {
                self.mark((index / cols) as usize);
            }
            self.cursor = cursor;
        }
        if self.selection != selection {
            for (start, end) in [self.selection, selection].into_iter().flatten() {
                self.rows[(start / cols) as usize..=(end / cols) as usize].fill(true);
            }
            self.selection = selection;
        }
        self.bands.clear();
        for (row, dirty) in self.rows.iter_mut().enumerate() {
            if !std::mem::take(dirty) {
                continue;
            }
            let row = row as u32;
            match self.bands.last_mut() {
                Some(last) if last.end == row => last.end += 1,
                _ => self.bands.push(DamageRows::new(row, row + 1)),
            }
        }
        &self.bands
    }
}

/// A half-open row band `[start, end)` covering the full column range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DamageRows {
    pub start: u32,
    pub end: u32,
}

impl DamageRows {
    pub(crate) const fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }

    fn union(self, other: Self) -> Self {
        Self {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

/// The disjoint row bands one image owes, sorted by start row. Bands never
/// overlap or touch (touching bands coalesce when recorded), so repainting
/// them costs the damaged rows only, not the gaps between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PartialDamage {
    bands: [DamageRows; HISTORY],
    count: usize,
}

impl PartialDamage {
    pub(crate) fn bands(&self) -> &[DamageRows] {
        &self.bands[..self.count]
    }
}

/// What one acquired image needs before it can be presented again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Update {
    /// The image already holds the current generation; present without drawing.
    Nothing,
    /// Repaint only these bands; the rest of the image is preserved.
    Partial(PartialDamage),
    /// Repaint the whole image; previous contents are undefined.
    Full,
}

const IMAGES: usize = 8;
/// Generations whose exactness is remembered. Older generations are treated
/// as inexact, which only ever costs a full redraw.
const RECORDED: usize = 16;

/// Exactness history for recent generations, indexed by `generation % RECORDED`.
///
/// An entry is valid only when `epoch` matches the current swapchain epoch and
/// `generation` matches the generation that slot describes; anything else is
/// unknown and conservatively inexact.
#[derive(Clone, Copy, Default)]
struct Recorded {
    generation: u64,
    epoch: u64,
    exact: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct ImageState {
    /// Content generation the image holds; 0 means "unknown/never drawn".
    valid: u64,
    /// Rows damaged since `valid` was drawn, as coalesced bands.
    bands: [Option<DamageRows>; HISTORY],
    band_count: usize,
}

fn push_band(
    bands: &mut [Option<DamageRows>; HISTORY],
    count: &mut usize,
    band: DamageRows,
) -> bool {
    if band.end <= band.start {
        return true;
    }
    for slot in bands[..*count].iter_mut().flatten() {
        if band.start <= slot.end && slot.start <= band.end {
            *slot = slot.union(band);
            return true;
        }
    }
    if *count == HISTORY {
        return false;
    }
    bands[*count] = Some(band);
    *count += 1;
    true
}

fn owed_bands(bands: &[Option<DamageRows>; HISTORY], count: usize) -> PartialDamage {
    let mut owed = PartialDamage {
        bands: [DamageRows::default(); HISTORY],
        count: 0,
    };
    for band in bands[..count].iter().flatten() {
        owed.bands[owed.count] = *band;
        owed.count += 1;
    }
    // Insertion sort: bands are recorded in generation order, not row order,
    // and there are at most HISTORY of them.
    for i in 1..owed.count {
        let mut j = i;
        while j > 0 && owed.bands[j - 1].start > owed.bands[j].start {
            owed.bands.swap(j - 1, j);
            j -= 1;
        }
    }
    // A later band can bridge two earlier ones. Drawing their overlap
    // twice after clearing once would blend glyph edges twice.
    let mut merged = 0;
    for i in 0..owed.count {
        let band = owed.bands[i];
        if merged > 0 && owed.bands[merged - 1].end >= band.start {
            owed.bands[merged - 1] = owed.bands[merged - 1].union(band);
        } else {
            owed.bands[merged] = band;
            merged += 1;
        }
    }
    owed.bands[merged..owed.count].fill(DamageRows::default());
    owed.count = merged;
    owed
}

/// Bounded per-image damage journal.
pub(crate) struct DamageJournal {
    generation: u64,
    /// Bumped whenever remembered content stops being trustworthy.
    epoch: u64,
    // Track whether each transition can be reconstructed from row bands.
    records: [Recorded; RECORDED],
    images: [ImageState; IMAGES],
    image_count: usize,
}

impl Default for DamageJournal {
    fn default() -> Self {
        Self {
            generation: 0,
            epoch: 0,
            records: [Recorded::default(); RECORDED],
            images: [ImageState::default(); IMAGES],
            image_count: 0,
        }
    }
}

impl DamageJournal {
    /// A new swapchain: every image is unknown and the next frame is a full redraw.
    pub(crate) fn reset(&mut self, image_count: usize) {
        self.generation = self.generation.wrapping_add(1);
        self.epoch = self.epoch.wrapping_add(1);
        self.images = [ImageState::default(); IMAGES];
        self.image_count = image_count.min(IMAGES);
    }

    fn record(&mut self, exact: bool, damaged: &[DamageRows]) {
        let slot = self.generation as usize % RECORDED;
        self.records[slot] = Recorded {
            generation: self.generation,
            epoch: self.epoch,
            exact,
        };
        if exact {
            self.push_damage(damaged);
        }
        // Inexact damage is not pushed as rows: no image may present across
        // it as if its pixels were current, so the rows would never be used.
    }

    fn push_damage(&mut self, damaged: &[DamageRows]) {
        for state in &mut self.images[..self.image_count] {
            // A never-drawn image is a full redraw anyway; a current one does
            // not need the bands until it is behind again.
            if state.valid == 0 || state.valid == self.generation {
                continue;
            }
            for &band in damaged {
                if !push_band(&mut state.bands, &mut state.band_count, band) {
                    // Overflow: forget the history and force a full redraw.
                    *state = ImageState::default();
                    break;
                }
            }
        }
    }

    /// Records a new frame of terminal content. `damaged` is the disjoint
    /// row bands that changed (any order), or empty when no row changed.
    ///
    /// `non_row` marks a frame whose visual change is not expressible as rows
    /// (for example after a palette change). Older images need a full draw.
    pub(crate) fn advance(&mut self, damaged: &[DamageRows], non_row: bool) {
        self.generation = self.generation.wrapping_add(1);
        self.record(!non_row, damaged);
    }

    /// Whether every transition from `from` to the current generation was
    /// exact. Unknown or evicted history is never exact.
    fn exact_since(&self, from: u64) -> bool {
        let mut generation = from.wrapping_add(1);
        while generation != self.generation.wrapping_add(1) {
            let record = self.records[generation as usize % RECORDED];
            if record.generation != generation || record.epoch != self.epoch || !record.exact {
                return false;
            }
            generation = generation.wrapping_add(1);
        }
        true
    }

    /// The work needed before `image` can present the current generation.
    ///
    /// Call [`DamageJournal::drawn`] after the frame is successfully
    /// submitted. A frame that defers or fails must not call it: the damage
    /// stays pending for the next attempt.
    pub(crate) fn update(&self, image: usize) -> Update {
        if image >= self.image_count {
            return Update::Full;
        }
        let state = &self.images[image];
        if state.valid == self.generation {
            return Update::Nothing;
        }
        if state.valid == 0 || !self.exact_since(state.valid) {
            return Update::Full;
        }
        let owed = owed_bands(&state.bands, state.band_count);
        if owed.count == 0 {
            // Nothing changed since this image was drawn: its pixels are
            // identical to the current content, present them unchanged.
            Update::Nothing
        } else {
            Update::Partial(owed)
        }
    }

    /// The image now holds the current generation.
    pub(crate) fn drawn(&mut self, image: usize) {
        if image < self.image_count {
            self.images[image] = ImageState {
                valid: self.generation,
                ..ImageState::default()
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(start: u32, end: u32) -> [DamageRows; 1] {
        [DamageRows::new(start, end)]
    }

    fn partial(bands: &[(u32, u32)]) -> Update {
        let mut damage = PartialDamage {
            bands: [DamageRows::default(); HISTORY],
            count: bands.len(),
        };
        for (slot, &(start, end)) in damage.bands[..bands.len()].iter_mut().zip(bands) {
            *slot = DamageRows::new(start, end);
        }
        Update::Partial(damage)
    }

    #[test]
    fn prepared_rows_survive_a_deferred_acquire_and_a_blink() {
        let mut pending = PendingDamage::default();
        pending.resize(8);
        let cursor = Some((23, 0));
        assert_eq!(pending.take(10, cursor, None), rows(0, 8));
        // The first prepare consumed the terminal's dirty set, but the
        // surface was unavailable. A retry sees a different set of rows.
        pending.mark(0);
        pending.mark(5);
        pending.mark(6);
        assert_eq!(
            pending.take(10, None, None),
            [
                DamageRows::new(0, 1),
                DamageRows::new(2, 3),
                DamageRows::new(5, 7)
            ]
        );
        assert!(pending.take(10, None, None).is_empty());
        assert_eq!(pending.take(10, cursor, None), rows(2, 3));
        assert_eq!(pending.take(10, Some((23, 2)), None), rows(2, 3));
        assert_eq!(pending.take(10, Some((39, 2)), None), rows(2, 4));
        assert!(pending.take(10, Some((39, 2)), None).is_empty());
    }

    #[test]
    fn overlay_changes_cover_previous_and_current_selection_rows() {
        let mut pending = PendingDamage::default();
        pending.resize(8);
        pending.take(10, None, None);
        assert_eq!(pending.take(10, None, Some((18, 20))), rows(1, 3));
        assert_eq!(
            pending.take(10, None, Some((50, 79))),
            [DamageRows::new(1, 3), DamageRows::new(5, 8)]
        );
        assert!(pending.take(10, None, Some((50, 79))).is_empty());
        assert_eq!(pending.take(10, None, None), rows(5, 8));
        pending.take(10, Some((79, 0)), Some((50, 79)));
        pending.resize(2);
        assert_eq!(pending.take(4, None, None), rows(0, 2));
    }

    #[test]
    fn a_later_band_bridging_earlier_damage_draws_each_row_once() {
        let mut journal = DamageJournal::default();
        journal.reset(2);
        journal.drawn(0);
        journal.drawn(1);
        journal.advance(&[DamageRows::new(1, 4), DamageRows::new(6, 9)], false);
        journal.drawn(1);
        journal.advance(&rows(3, 8), false);
        assert_eq!(journal.update(0), partial(&[(1, 9)]));
        assert_eq!(journal.update(1), partial(&[(3, 8)]));
    }

    #[test]
    fn fresh_journal_needs_a_full_redraw() {
        let mut journal = DamageJournal::default();
        journal.reset(3);
        assert_eq!(journal.update(0), Update::Full);
        journal.drawn(0);
        assert_eq!(journal.update(0), Update::Nothing);
        // Another image never received that generation.
        assert_eq!(journal.update(1), Update::Full);
    }

    #[test]
    fn per_image_damage_is_accumulated_until_drawn() {
        let mut journal = DamageJournal::default();
        journal.reset(2);
        journal.drawn(0);
        journal.drawn(1);
        journal.advance(&rows(4, 6), false);
        assert_eq!(journal.update(0), partial(&[(4, 6)]));
        journal.advance(&rows(10, 12), false);
        // Image 0 was not drawn for the second change, so it owes both bands.
        assert_eq!(journal.update(0), partial(&[(4, 6), (10, 12)]));
        journal.drawn(0);
        assert_eq!(journal.update(0), Update::Nothing);
        // Image 1 kept its own history and still owes both bands.
        assert_eq!(journal.update(1), partial(&[(4, 6), (10, 12)]));
        journal.drawn(1);
        assert_eq!(journal.update(1), Update::Nothing);
    }

    #[test]
    fn overlapping_bands_coalesce() {
        let mut journal = DamageJournal::default();
        journal.reset(1);
        journal.drawn(0);
        journal.advance(&rows(2, 5), false);
        journal.advance(&rows(4, 8), false);
        assert_eq!(journal.update(0), partial(&[(2, 8)]));
    }

    #[test]
    fn disjoint_bands_stay_disjoint() {
        let mut journal = DamageJournal::default();
        journal.reset(1);
        journal.drawn(0);
        journal.advance(&rows(2, 5), false);
        journal.advance(&rows(20, 22), false);
        assert_eq!(journal.update(0), partial(&[(2, 5), (20, 22)]));
    }

    #[test]
    fn owed_bands_are_sorted_by_row() {
        let mut journal = DamageJournal::default();
        journal.reset(1);
        journal.drawn(0);
        journal.advance(&rows(20, 22), false);
        journal.advance(&rows(2, 5), false);
        assert_eq!(journal.update(0), partial(&[(2, 5), (20, 22)]));
    }

    #[test]
    fn overflow_forces_a_full_redraw() {
        let mut journal = DamageJournal::default();
        journal.reset(1);
        journal.drawn(0);
        for n in 0..=HISTORY as u32 {
            // Disjoint bands never coalesce; one past HISTORY overflows.
            journal.advance(&rows(n * 3, n * 3 + 1), false);
        }
        assert_eq!(journal.update(0), Update::Full);
        // After the forced full redraw the journal is clean again.
        journal.drawn(0);
        assert_eq!(journal.update(0), Update::Nothing);
    }

    #[test]
    fn swapchain_reset_forces_full() {
        let mut journal = DamageJournal::default();
        journal.reset(2);
        journal.drawn(1);
        assert_eq!(journal.update(1), Update::Nothing);
        // A new swapchain discards every image's contents.
        journal.reset(2);
        assert_eq!(journal.update(1), Update::Full);
        // Out-of-range images (a shrunken swapchain) are always full.
        assert_eq!(journal.update(7), Update::Full);
    }

    #[test]
    fn unchanged_content_can_be_presented_without_drawing() {
        let mut journal = DamageJournal::default();
        journal.reset(2);
        journal.drawn(0);
        // One generation passes with no damage: image 0 is stale but its
        // pixels are identical to the current content.
        journal.advance(&[], false);
        assert_eq!(journal.update(0), Update::Nothing);
        journal.drawn(0);
        journal.advance(&rows(3, 4), false);
        journal.drawn(1);
        // Image 0 was drawn before the change and now owes the band.
        assert_eq!(journal.update(0), partial(&[(3, 4)]));
    }

    #[test]
    fn focus_loss_without_row_damage_forces_a_full_redraw() {
        let mut journal = DamageJournal::default();
        journal.reset(2);
        journal.drawn(0);
        // The cursor style changed; no row is dirty.
        journal.advance(&[], true);
        assert_eq!(journal.update(0), Update::Full);
        journal.drawn(0);
        assert_eq!(journal.update(0), Update::Nothing);
    }

    #[test]
    fn focus_regain_without_row_damage_forces_a_full_redraw() {
        let mut journal = DamageJournal::default();
        journal.reset(2);
        journal.drawn(0);
        journal.advance(&[], true);
        journal.drawn(0);
        // Focus regained: the cursor is filled again, still no dirty row.
        journal.advance(&[], true);
        assert_eq!(journal.update(0), Update::Full);
        journal.drawn(0);
        assert_eq!(journal.update(0), Update::Nothing);
    }

    #[test]
    fn cursor_blink_without_row_damage_forces_a_full_redraw() {
        let mut journal = DamageJournal::default();
        journal.reset(1);
        journal.drawn(0);
        journal.advance(&[], true);
        assert_eq!(journal.update(0), Update::Full);
    }

    #[test]
    fn images_at_different_generations_each_decide_from_their_own() {
        let mut journal = DamageJournal::default();
        journal.reset(3);
        journal.drawn(0);
        journal.advance(&rows(1, 2), false);
        journal.drawn(1);
        journal.advance(&[], true);
        // Image 0 predates the inexact transition: full.
        assert_eq!(journal.update(0), Update::Full);
        // Image 1 was drawn before it too: full.
        assert_eq!(journal.update(1), Update::Full);
        journal.drawn(1);
        // Repairing image 1 does not make image 0's history exact.
        assert_eq!(journal.update(0), Update::Full);
    }

    #[test]
    fn exact_transitions_after_an_inexact_one_present_unchanged() {
        let mut journal = DamageJournal::default();
        journal.reset(1);
        journal.drawn(0);
        journal.advance(&[], true);
        journal.drawn(0);
        journal.advance(&[], false);
        assert_eq!(journal.update(0), Update::Nothing);
        journal.advance(&rows(5, 6), false);
        assert_eq!(journal.update(0), partial(&[(5, 6)]));
    }

    #[test]
    fn reacquired_repaired_image_is_a_no_op() {
        let mut journal = DamageJournal::default();
        journal.reset(2);
        journal.drawn(0);
        journal.advance(&[], true);
        assert_eq!(journal.update(1), Update::Full);
        journal.drawn(1);
        // Image 0 is still stale, image 1 is repaired; reacquiring image 1
        // while the generation is unchanged is a genuine no-op.
        assert_eq!(journal.update(1), Update::Nothing);
        assert_eq!(journal.update(0), Update::Full);
    }

    #[test]
    fn evicted_history_is_never_exact() {
        let mut journal = DamageJournal::default();
        journal.reset(1);
        journal.drawn(0);
        // Enough exact generations to overwrite the record of the oldest
        // transition since this image was drawn.
        for _ in 0..=RECORDED {
            journal.advance(&[], false);
        }
        assert_eq!(journal.update(0), Update::Full);
    }

    #[test]
    fn deferred_frame_keeps_damage_pending() {
        let mut journal = DamageJournal::default();
        journal.reset(1);
        journal.drawn(0);
        journal.advance(&rows(2, 3), false);
        // A deferred render decides but never submits: no `drawn`.
        assert_eq!(journal.update(0), partial(&[(2, 3)]));
        assert_eq!(journal.update(0), partial(&[(2, 3)]));
        journal.drawn(0);
        assert_eq!(journal.update(0), Update::Nothing);
    }

    #[test]
    fn failed_frame_is_retried_as_full_after_an_inexact_transition() {
        let mut journal = DamageJournal::default();
        journal.reset(1);
        journal.drawn(0);
        journal.advance(&[], true);
        // The render errored before submitting: no `drawn`.
        assert_eq!(journal.update(0), Update::Full);
        assert_eq!(journal.update(0), Update::Full);
    }

    #[test]
    fn genuine_no_op_updates_return_nothing() {
        let mut journal = DamageJournal::default();
        journal.reset(2);
        journal.drawn(0);
        journal.drawn(1);
        assert_eq!(journal.update(0), Update::Nothing);
        assert_eq!(journal.update(1), Update::Nothing);
        journal.advance(&[], false);
        // No content changed at all; both images are pixel-equivalent.
        assert_eq!(journal.update(0), Update::Nothing);
        assert_eq!(journal.update(1), Update::Nothing);
    }
}
