//! QUASAR Q4: pixel equivalence of the flat-attribute dense background path.
//!
//! For every scenario the production renderer and a renderer with the
//! experimental flat-attribute dense path enabled must produce identical
//! readbacks, every channel including alpha. Scenarios that do not select
//! the dense path are still compared: the experiment must change nothing
//! there either.

use aura_config::Palette;
use aura_core::{SelectionPoint, Terminal};
use aura_render::OffscreenRenderer;
use aura_text::Font;

fn require_gpu() -> bool {
    match OffscreenRenderer::new(1, 1) {
        Ok(_) => true,
        Err(error) => {
            eprintln!("Vulkan device unavailable: {error}");
            false
        }
    }
}

#[derive(Clone, Copy)]
enum Content {
    Uniform,
    Random,
    Checker,
    HorizontalRuns,
    VerticalRuns,
    Sparse,
    Truecolor,
    Transparent,
    Selection,
    Cursor,
    Unicode,
    Inverse,
}

fn color(row: usize, col: usize) -> (u8, u8, u8) {
    (
        ((row * 17 + col * 31) % 256) as u8,
        ((row * 43 + col * 13) % 256) as u8,
        ((row * 7 + col * 53) % 256) as u8,
    )
}

fn fill(terminal: &mut Terminal, content: Content, cols: usize, rows: usize) {
    match content {
        Content::Cursor => {
            terminal.process(b"\x1b[?25h");
        }
        Content::Selection => {
            for row in 0..rows {
                terminal.process(format!("\x1b[{};1H", row + 1).as_bytes());
                for col in 0..cols {
                    let (r, g, b) = color(row, col);
                    terminal.process(format!("\x1b[48;2;{r};{g};{b}mA").as_bytes());
                }
            }
            terminal.set_selection(
                SelectionPoint { line: 0, column: 0 },
                SelectionPoint {
                    line: (rows / 2) as u64,
                    column: cols.saturating_sub(1),
                },
            );
        }
        _ => {
            terminal.process(b"\x1b[?25l\x1b[H\x1b[2J");
            for row in 0..rows {
                terminal.process(format!("\x1b[{};1H", row + 1).as_bytes());
                for col in 0..cols {
                    let painted = match content {
                        Content::Uniform => true,
                        Content::Random => true,
                        Content::Checker => (row + col) % 2 == 0,
                        Content::HorizontalRuns => row % 3 != 1,
                        Content::VerticalRuns => col % 4 != 2,
                        Content::Sparse => (row * 7 + col * 13) % 10 < 1,
                        Content::Truecolor => (row + col) % 2 == 0,
                        Content::Transparent => true,
                        Content::Unicode => (row + col) % 2 == 0,
                        Content::Inverse => (row + col) % 3 == 0,
                        Content::Selection | Content::Cursor => unreachable!("handled above"),
                    };
                    if !painted {
                        terminal.process(b" ");
                        continue;
                    }
                    let (r, g, b) = color(row, col);
                    let sequence = match content {
                        Content::Truecolor => {
                            format!("\x1b[38;2;{r};{g};{b}m\x1b[48;2;{b};{g};{r}mA")
                        }
                        Content::Transparent => {
                            // A dark foreground over a colored background.
                            format!("\x1b[48;2;{r};{g};{b}m\x1b[38;5;0m ")
                        }
                        Content::Unicode => format!("\x1b[48;2;{r};{g};{b}m界"),
                        Content::Inverse => {
                            format!("\x1b[7m\x1b[48;2;{r};{g};{b}mA\x1b[27m")
                        }
                        Content::Selection | Content::Cursor => unreachable!("handled above"),
                        _ => format!("\x1b[48;2;{r};{g};{b}mA"),
                    };
                    terminal.process(sequence.as_bytes());
                }
            }
        }
    }
}

fn render(
    content: Content,
    size: f32,
    pad: (u32, u32),
    spacing: (i32, i32),
    flat: bool,
) -> Vec<u8> {
    let mut font = Font::load(None, size).unwrap();
    let metrics = font.metrics();
    let (cols, rows) = (13usize, 7usize);
    let cw = (metrics.width as i32 + spacing.0).max(1) as u32;
    let ch = (metrics.height as i32 + spacing.1).max(1) as u32;
    let width = cw * cols as u32 + 2 * pad.0;
    let height = ch * rows as u32 + 2 * pad.1;
    let mut terminal = Terminal::new(cols, rows).unwrap();
    let mut renderer = OffscreenRenderer::new(width, height).unwrap();
    renderer.set_padding(pad.0, pad.1);
    renderer.set_cell_spacing(spacing.0, spacing.1);
    if flat {
        renderer
            .set_dense_background_experiment(true, true)
            .unwrap();
    }
    let mut palette = Palette::DARK;
    palette.background = 0x10_20_30;
    renderer.set_palette(palette);
    fill(&mut terminal, content, cols, rows);
    renderer.render(&mut terminal, &mut font).unwrap()
}

#[test]
fn flat_attribute_dense_path_is_pixel_identical_to_production() {
    if !require_gpu() {
        eprintln!("skipped: no Vulkan 1.3 graphics device available");
        return;
    }
    let contents = [
        ("uniform", Content::Uniform),
        ("random", Content::Random),
        ("checker", Content::Checker),
        ("horizontal runs", Content::HorizontalRuns),
        ("vertical runs", Content::VerticalRuns),
        ("sparse", Content::Sparse),
        ("truecolor", Content::Truecolor),
        ("transparent", Content::Transparent),
        ("selection", Content::Selection),
        ("cursor", Content::Cursor),
        ("unicode", Content::Unicode),
        ("inverse", Content::Inverse),
    ];
    for (name, content) in contents {
        for size in [9.0, 18.0] {
            for (pad, spacing) in [((0, 0), (0, 0)), ((4, 5), (1, 2)), ((3, 0), (0, 1))] {
                let production = render(content, size, pad, spacing, false);
                let flat = render(content, size, pad, spacing, true);
                assert_eq!(production.len(), flat.len(), "{name} size={size}");
                let differing = production
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(flat.as_chunks::<4>().0)
                    .filter(|(a, b)| a != b)
                    .count();
                assert_eq!(
                    differing, 0,
                    "{name} size={size} pad={pad:?} spacing={spacing:?}: {differing} pixels differ"
                );
            }
        }
    }
}

#[test]
fn flat_attribute_dense_path_matches_after_geometry_and_damage_changes() {
    if !require_gpu() {
        eprintln!("skipped: no Vulkan 1.3 graphics device available");
        return;
    }
    let mut font = Font::load(None, 18.0).unwrap();
    let (width, height) = (400, 240);
    let mut terminal = Terminal::new(25, 10).unwrap();
    fill(&mut terminal, Content::Random, 25, 10);
    let mut production = OffscreenRenderer::new(width, height).unwrap();
    let mut flat = OffscreenRenderer::new(width, height).unwrap();
    flat.set_dense_background_experiment(true, true).unwrap();
    let compare = |production: &mut OffscreenRenderer,
                   flat: &mut OffscreenRenderer,
                   terminal: &mut Terminal,
                   font: &mut Font,
                   label: &str| {
        let a = production.render(terminal, font).unwrap();
        let b = flat.render(terminal, font).unwrap();
        assert!(a == b, "{label}: readbacks differ");
    };
    compare(
        &mut production,
        &mut flat,
        &mut terminal,
        &mut font,
        "initial",
    );
    // Terminal grid resize: the renderer re-derives its geometry.
    terminal.resize(31, 12).unwrap();
    fill(&mut terminal, Content::Random, 31, 12);
    compare(
        &mut production,
        &mut flat,
        &mut terminal,
        &mut font,
        "grid resize",
    );
    // Incremental damage: only a rectangle is repainted.
    production.set_damage(Some((10, 10, 120, 80)));
    flat.set_damage(Some((10, 10, 120, 80)));
    compare(
        &mut production,
        &mut flat,
        &mut terminal,
        &mut font,
        "damage",
    );
    // Padding and spacing changes are a fresh geometry for both.
    production.set_padding(6, 4);
    flat.set_padding(6, 4);
    production.set_cell_spacing(1, 1);
    flat.set_cell_spacing(1, 1);
    compare(
        &mut production,
        &mut flat,
        &mut terminal,
        &mut font,
        "padding",
    );
}
