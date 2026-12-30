//! Row-local graphemes in column order. Each block indexes 64 columns;
//! its prefix count makes arbitrary cell lookups independent of row width.
use crate::grapheme::Grapheme;
use std::ops::Range;

const BLOCK: usize = u64::BITS as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Block {
    first: usize,
    mask: u64,
}

impl Block {
    fn rank(self, bit: u64) -> usize {
        self.first + (self.mask & (bit - 1)).count_ones() as usize
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GraphemeMap {
    blocks: Vec<Block>,
    values: Vec<Grapheme>,
}

impl GraphemeMap {
    pub(crate) fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn recycle(&mut self) {
        if self.is_empty() {
            self.clear();
        } else {
            self.blocks.clear();
            self.values.clear();
        }
    }

    pub(crate) fn is_clear_from(&self, column: usize) -> bool {
        self.blocks.last().is_none_or(|block| {
            column >= self.blocks.len() * BLOCK - block.mask.leading_zeros() as usize
        })
    }

    #[inline]
    fn index(&self, column: usize) -> Option<usize> {
        let block = self.blocks.get(column / BLOCK)?;
        let bit = 1 << (column % BLOCK);
        (block.mask & bit != 0).then(|| block.rank(bit))
    }

    #[inline]
    pub(crate) fn get(&self, column: usize) -> Option<&Grapheme> {
        self.index(column).map(|index| &self.values[index])
    }

    pub(crate) fn get_mut(&mut self, column: usize) -> Option<&mut Grapheme> {
        self.index(column).map(|index| &mut self.values[index])
    }

    /// Number of stored clusters strictly before this column.
    fn before(&self, column: usize) -> usize {
        self.blocks
            .get(column / BLOCK)
            .map_or(self.values.len(), |block| block.rank(1 << (column % BLOCK)))
    }

    fn append(&mut self, column: usize, value: Grapheme) {
        debug_assert!(self.is_clear_from(column));
        let index = column / BLOCK;
        if index >= self.blocks.len() {
            self.blocks.resize(
                index + 1,
                Block {
                    first: self.values.len(),
                    mask: 0,
                },
            );
        }
        self.blocks[index].mask |= 1 << (column % BLOCK);
        self.values.push(value);
    }

    pub(crate) fn set(&mut self, column: usize, value: Option<Grapheme>) {
        if self.is_clear_from(column) {
            if let Some(value) = value {
                self.append(column, value);
            }
            return;
        }
        let index = column / BLOCK;
        let bit = 1 << (column % BLOCK);
        let block = &mut self.blocks[index];
        let slot = block.rank(bit);
        match (block.mask & bit != 0, value) {
            (true, Some(value)) => self.values[slot] = value,
            (false, Some(value)) => {
                self.values.insert(slot, value);
                block.mask |= bit;
                for next in &mut self.blocks[index + 1..] {
                    next.first += 1;
                }
            }
            (true, None) => self.clear_range(column..column + 1),
            (false, None) => {}
        }
    }

    /// Visit only populated columns in display order.
    fn columns(blocks: &[Block], start: usize) -> impl Iterator<Item = usize> + '_ {
        blocks
            .iter()
            .enumerate()
            .skip(start / BLOCK)
            .flat_map(move |(index, block)| {
                let base = index * BLOCK;
                let mut bits = block.mask & (u64::MAX << start.saturating_sub(base));
                std::iter::from_fn(move || {
                    if bits == 0 {
                        return None;
                    }
                    let offset = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    Some(base + offset)
                })
            })
    }

    /// Cell edits preserve the relative order of surviving clusters. Rebuild
    /// the masks while retaining the original allocation for their text.
    pub(crate) fn reposition(&mut self, mut dest: impl FnMut(usize) -> Option<usize>) {
        if self.is_empty() {
            return;
        }
        let old = std::mem::take(&mut self.blocks);
        let mut columns = Self::columns(&old, 0);
        let mut first = 0;
        self.values.retain(|_| {
            let column = columns.next().expect("one cluster per set bit");
            let Some(new_column) = dest(column) else {
                return false;
            };
            let index = new_column / BLOCK;
            if index >= self.blocks.len() {
                self.blocks.resize(index + 1, Block { first, mask: 0 });
            }
            self.blocks[index].mask |= 1 << (new_column % BLOCK);
            first += 1;
            true
        });
        if self.is_empty() {
            self.clear();
        }
    }

    pub(crate) fn clear_range(&mut self, range: Range<usize>) {
        if self.is_clear_from(range.start) || range.is_empty() {
            return;
        }
        let start = self.before(range.start);
        let end = self.before(range.end);
        if start == end {
            return;
        }
        if end - start == self.values.len() {
            self.clear();
            return;
        }
        self.values.drain(start..end);
        let mut removed = 0;
        for (index, block) in self.blocks.iter_mut().enumerate().skip(range.start / BLOCK) {
            block.first -= removed;
            let base = index * BLOCK;
            if base < range.end {
                let low = range.start.saturating_sub(base);
                let high = (range.end - base).min(BLOCK);
                let mask = (u64::MAX << low) & (u64::MAX >> (BLOCK - high));
                removed += (block.mask & mask).count_ones() as usize;
                block.mask &= !mask;
            }
        }
        while self.blocks.last().is_some_and(|block| block.mask == 0) {
            self.blocks.pop();
        }
    }

    pub(crate) fn write_accents(&mut self, range: Range<usize>, text: &str, accents: &[(u8, u16)]) {
        let start = range.start;
        self.clear_range(range);
        if accents.is_empty() {
            return;
        }
        let append = self.is_clear_from(start);
        self.values.reserve_exact(accents.len());
        for &(column, offset) in accents {
            let offset = usize::from(offset);
            let value = Grapheme::from_str(&text[offset..offset + 3]);
            let column = start + usize::from(column);
            if append {
                self.append(column, value);
            } else {
                self.set(column, Some(value));
            }
        }
    }

    pub(crate) fn copy_span(&mut self, source: &Self, start: usize, count: usize, dest: usize) {
        if source.is_clear_from(start) {
            return;
        }
        let values = &source.values[source.before(start)..source.before(start + count)];
        for (column, value) in Self::columns(&source.blocks, start).zip(values) {
            self.append(dest + (column - start), value.clone());
        }
    }

    pub(crate) fn clone_prefix(&self, width: usize) -> Self {
        let mut copy = Self::default();
        copy.copy_span(self, 0, width, 0);
        copy
    }

    #[cfg(test)]
    pub(crate) fn buffers(&self) -> (*const Grapheme, usize, usize) {
        (
            self.values.as_ptr(),
            self.values.capacity(),
            self.blocks.capacity(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cell, Grid};
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    #[test]
    fn row_edits_across_mask_boundaries_match_dense_text() {
        const WIDTH: usize = 201;
        let mut runner = TestRunner::new_with_rng(
            Config {
                cases: 256,
                failure_persistence: None,
                ..Config::default()
            },
            TestRng::from_seed(RngAlgorithm::ChaCha, &[0x36; 32]),
        );
        let edits = prop::collection::vec((0u8..7, 0usize..WIDTH, 0usize..=WIDTH), 1..128);
        runner
            .run(&edits, |edits| {
                let mut grid = Grid::new(WIDTH, 1).unwrap();
                let mut dense = [None; WIDTH];
                let long = format!("o{}", "\u{308}".repeat(16));
                for at in [0, 1, 63, 64, 65, 127, 128, 191, 192, 200] {
                    grid.set_grapheme(0, at, "e\u{301}", Cell::EMPTY);
                    dense[at] = Some("e\u{301}");
                }
                for (op, at, count) in edits {
                    let amount = count.min(WIDTH - at);
                    match op {
                        0..=2 => {
                            let text = ["e\u{301}", &long, "a"][op as usize];
                            grid.set_grapheme(0, at, text, Cell::EMPTY);
                            dense[at] = (op != 2).then_some(text);
                        }
                        3 => {
                            grid.insert_cells(0, at, count);
                            dense[at..].rotate_right(amount);
                            dense[at..at + amount].fill(None);
                        }
                        4 => {
                            grid.delete_cells(0, at, count);
                            dense[at..].rotate_left(amount);
                            dense[WIDTH - amount..].fill(None);
                        }
                        5 if amount > 0 => {
                            grid.write_ascii(0, at, &vec![b'x'; amount], Cell::EMPTY, None, None);
                            dense[at..at + amount].fill(None);
                        }
                        _ => {
                            grid.clear_cell(0, at);
                            dense[at] = None;
                        }
                    }
                    for (column, expected) in dense.iter().enumerate() {
                        prop_assert_eq!(grid.stored_grapheme(0, column), *expected);
                    }
                }
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn disjoint_copies_rebase_columns_and_keep_only_occupied_slots() {
        let mut source = GraphemeMap::default();
        for column in [0, 2, 63, 64, 127, 128, 129, 256, 400] {
            source.set(column, Some(Grapheme::from_str(&format!("e{column}"))));
        }
        for start in [0, 1, 62, 63, 64, 65, 126, 127, 128, 129] {
            let mut copy = source.clone_prefix(63);
            copy.copy_span(&source, start, 260, 65);
            assert_eq!(copy.get(63), None);
            assert_eq!(copy.get(64), None);
            for offset in 0..260 {
                assert_eq!(copy.get(65 + offset), source.get(start + offset));
            }
            assert!(copy.is_clear_from(325));
        }
        assert_eq!(source.values.len(), 9);
        assert_eq!(source.blocks.len(), 7);
        source.clear_range(0..401);
        assert_eq!(source.buffers(), GraphemeMap::default().buffers());
    }
}
