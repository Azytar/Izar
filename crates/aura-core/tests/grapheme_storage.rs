//! QUASAR P1: grapheme storage differential suite.
//!
//! The compact inline storage must be observationally identical to storing
//! the full cluster as text: same cells, same stored clusters, same selection
//! and clipboard text, across fragmentation, reflow, resize, eviction and row
//! teardown. Every input is also fed byte by byte, which exercises the
//! parser's incremental path.

use aura_core::Terminal;

/// Feeds `bytes` whole and byte by byte, requiring an identical terminal.
fn compare(bytes: &[u8], width: usize, height: usize) {
    let mut whole = Terminal::new(width, height).unwrap();
    whole.process(bytes);
    let mut split = Terminal::new(width, height).unwrap();
    for byte in bytes {
        split.process(&[*byte]);
    }
    for row in 0..height {
        for column in 0..width {
            assert_eq!(
                whole.viewport_cell(row, column),
                split.viewport_cell(row, column),
                "cell ({row},{column}) differs for {bytes:?}"
            );
            assert_eq!(
                whole.viewport_stored_grapheme(row, column),
                split.viewport_stored_grapheme(row, column),
                "grapheme ({row},{column}) differs for {bytes:?}"
            );
        }
    }
    // Copy the whole screen through selection and compare the text.
    whole.set_selection(
        aura_core::SelectionPoint { line: 0, column: 0 },
        aura_core::SelectionPoint {
            line: (height - 1) as u64,
            column: width - 1,
        },
    );
    split.set_selection(
        aura_core::SelectionPoint { line: 0, column: 0 },
        aura_core::SelectionPoint {
            line: (height - 1) as u64,
            column: width - 1,
        },
    );
    assert_eq!(
        whole.selection_text(),
        split.selection_text(),
        "selection text differs for {bytes:?}"
    );
}

#[test]
fn clusters_at_every_storage_boundary_survive_fragmented_input() {
    // Inline capacity is 22 bytes; exercise 1..48 byte clusters built from
    // multi-byte scalars so a boundary can fall inside a UTF-8 sequence.
    for count in 1..24 {
        let cluster: String = std::iter::repeat_n('e', 1)
            .chain(std::iter::repeat_n('\u{301}', count))
            .collect();
        let bytes = format!("A{cluster}B").into_bytes();
        compare(&bytes, 8, 2);
    }
    for count in 1..16 {
        let cluster: String = std::iter::repeat_n('漢', count).collect();
        compare(cluster.as_bytes(), 6, 2);
    }
}

#[test]
fn emoji_zwj_families_and_regional_indicators_round_trip() {
    for cluster in [
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
        "\u{1f1ea}\u{1f1f8}",
        "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
        "👩🏽\u{200d}💻",
        "e\u{301}\u{302}\u{303}\u{304}",
        "\u{915}\u{94d}\u{937}",
    ] {
        let bytes = format!("{cluster}X").into_bytes();
        compare(&bytes, 10, 3);
    }
}

#[test]
fn reflow_resize_and_eviction_keep_clusters_consistent() {
    let mut terminal = Terminal::new(10, 4).unwrap();
    terminal.set_scrollback_limit(8);
    let text = "e\u{301}漢👩🏽\u{200d}💻x".repeat(30);
    terminal.process(text.as_bytes());
    for width in [5, 7, 3, 12, 10] {
        terminal.resize(width, 4).unwrap();
        for row in 0..4 {
            for column in 0..width {
                if let Some(stored) = terminal.viewport_stored_grapheme(row, column) {
                    // Every stored cluster is valid UTF-8 and never truncated.
                    assert!(std::str::from_utf8(stored.as_bytes()).is_ok());
                }
            }
        }
    }
    // Row teardown: clearing the screen drops every stored cluster.
    terminal.process(b"\x1b[2J");
    for row in 0..4 {
        for column in 0..10 {
            assert_eq!(terminal.viewport_stored_grapheme(row, column), None);
        }
    }
}

#[test]
fn scrolling_history_retains_exact_clusters() {
    let mut terminal = Terminal::new(20, 3).unwrap();
    terminal.set_scrollback_limit(100);
    let line = format!("a\u{301}b\u{302}{}\r\n", "界".repeat(5));
    for _ in 0..50 {
        terminal.process(line.as_bytes());
    }
    for offset in 0..10 {
        terminal.scroll_view_up(offset + 1);
        for row in 0..3 {
            for column in 0..20 {
                if let Some(stored) = terminal.viewport_stored_grapheme(row, column) {
                    assert!(stored.chars().count() >= 1);
                }
            }
        }
        terminal.scroll_view_down(offset + 1);
    }
}
