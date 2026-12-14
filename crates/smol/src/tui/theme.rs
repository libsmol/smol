use crate::tui::Spans;
use clap::ValueEnum;
use ratatui::buffer::{Buffer, Cell};
use ratatui::style::{Color, Style};
use std::f32::consts::TAU;
use std::sync::{LazyLock, OnceLock};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

/// Dracula, or Alucard, its light counterpart
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum Theme {
    /// Dracula
    #[default]
    Dark,
    /// Alucard
    Light,
}

// The colors stand for slots of the theme's palette, which `paint` turns them into as the last
// step of drawing a frame, so smol draws no other indexed color
pub(crate) const BG: Color = Color::Indexed(0);
pub(crate) const BAND: Color = Color::Indexed(1);
pub(crate) const LINE: Color = Color::Indexed(2);
pub(crate) const FG: Color = Color::Indexed(3);
pub(crate) const COMMENT: Color = Color::Indexed(4);
pub(crate) const PURPLE: Color = Color::Indexed(5);
pub(crate) const PINK: Color = Color::Indexed(6);
pub(crate) const CYAN: Color = Color::Indexed(7);
pub(crate) const GREEN: Color = Color::Indexed(8);
pub(crate) const ORANGE: Color = Color::Indexed(9);
pub(crate) const RED: Color = Color::Indexed(10);
pub(crate) const YELLOW: Color = Color::Indexed(11);

/// A slot, its color as truecolor terminals show it, and the color of the 256-color palette that
/// shows it on the others, picked for its hue and its contrast with the background
type Shade = (Color, (u8, u8, u8), u8);

const DRACULA: [Shade; 12] = [
    (BG, (0x28, 0x2A, 0x36), 235),
    (BAND, (0x34, 0x37, 0x46), 237),
    (LINE, (0x44, 0x47, 0x5A), 238),
    (FG, (0xF8, 0xF8, 0xF2), 231),
    (COMMENT, (0x62, 0x72, 0xA4), 67),
    (PURPLE, (0xBD, 0x93, 0xF9), 141),
    (PINK, (0xFF, 0x79, 0xC6), 212),
    (CYAN, (0x8B, 0xE9, 0xFD), 117),
    (GREEN, (0x50, 0xFA, 0x7B), 48),
    (ORANGE, (0xFF, 0xB8, 0x6C), 215),
    (RED, (0xFF, 0x55, 0x55), 203),
    (YELLOW, (0xF1, 0xFA, 0x8C), 228),
];
/// With the color of Alucard's floating elements for bands and its selection for lines
const ALUCARD: [Shade; 12] = [
    (BG, (0xFF, 0xFB, 0xEB), 231),
    (BAND, (0xEF, 0xED, 0xDC), 255),
    (LINE, (0xCF, 0xCF, 0xDE), 252),
    (FG, (0x1F, 0x1F, 0x1F), 234),
    (COMMENT, (0x6C, 0x66, 0x4B), 241),
    (PURPLE, (0x64, 0x4A, 0xC9), 62),
    (PINK, (0xA3, 0x14, 0x4D), 125),
    (CYAN, (0x03, 0x6A, 0x96), 24),
    (GREEN, (0x14, 0x71, 0x0A), 22),
    (ORANGE, (0xA3, 0x4D, 0x14), 130),
    (RED, (0xCB, 0x3A, 0x2A), 160),
    (YELLOW, (0x84, 0x6E, 0x15), 94),
];

/// Intensity of each level of the 6×6×6 cube in the 256-color palette
const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];
/// How long the logo's colors take to go from purple to pink and back
const WAVE_EVERY: Duration = Duration::from_secs(4);
/// How many columns one cycle of the logo's colors spans
const WAVE_COLUMNS: f32 = 32.0;
/// How often the shimmer's light moves on to the next grapheme
const SHIMMER_EVERY: Duration = Duration::from_millis(70);
/// Graphemes' worth of dark between two passes of the shimmer
const SHIMMER_GAP: usize = 8;

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static THEME: OnceLock<Theme> = OnceLock::new();

/// For the host to call once, before anything is drawn
pub(crate) fn set(theme: Theme) {
    THEME.set(theme).expect("theme");
}

/// The theme `named`, or else the one the terminal's `background` asks for by its perceived
/// brightness, or else the dark one
pub(crate) fn chosen(named: Option<Theme>, background: Option<(u8, u8, u8)>) -> Theme {
    if let Some(theme) = named {
        return theme;
    }
    let Some((red, green, blue)) = background else {
        return Theme::Dark;
    };

    let brightness = 0.299 * f32::from(red) + 0.587 * f32::from(green) + 0.114 * f32::from(blue);
    match brightness >= 127.5 {
        true => Theme::Light,
        false => Theme::Dark,
    }
}

fn current() -> Theme {
    THEME.get().copied().unwrap_or_default()
}

fn palette() -> &'static [Shade] {
    match current() {
        Theme::Dark => &DRACULA,
        Theme::Light => &ALUCARD,
    }
}

fn shade(slot: Color) -> Option<&'static Shade> {
    palette().iter().find(|(known, _, _)| *known == slot)
}

/// The shade of a slot, which both palettes give every slot
fn picked(slot: Color) -> &'static Shade {
    shade(slot).expect("slot")
}

/// The color a slot stands for in the theme, and any other color as it is
pub(crate) fn rgb(color: Color) -> Color {
    match shade(color) {
        Some((_, (red, green, blue), _)) => Color::Rgb(*red, *green, *blue),
        None => color,
    }
}

/// A slot's color as a terminal shows it with `truecolor` or with 256 colors
pub(crate) fn shown(slot: Color, truecolor: bool) -> Color {
    let (_, exact, index) = picked(slot);
    let indexed = xterm(*index).filter(|_| !truecolor);
    let (red, green, blue) = indexed.unwrap_or(*exact);
    Color::Rgb(red, green, blue)
}

/// What the 256-color palette shows at `index`, None for the first 16, which terminals pick
fn xterm(index: u8) -> Option<(u8, u8, u8)> {
    match index {
        232.. => {
            let value = 8 + (index - 232) * 10;
            Some((value, value, value))
        }
        16.. => {
            let cube = usize::from(index - 16);
            Some((CUBE[cube / 36], CUBE[cube / 6 % 6], CUBE[cube % 6]))
        }
        _ => None,
    }
}

/// Gives every cell the colors its slots stand for, the last step of drawing a frame
pub(crate) fn paint(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        cell.fg = rgb(cell.fg);
        cell.bg = rgb(cell.bg);
    }
}

/// The variables the page smol web serves takes its colors from
pub(crate) fn css() -> String {
    let scheme = match current() {
        Theme::Dark => "dark",
        Theme::Light => "light",
    };
    let mut css = format!(":root {{\n  color-scheme: {scheme};\n");
    let variables = [
        ("bg", BG),
        ("band", BAND),
        ("line", LINE),
        ("fg", FG),
        ("comment", COMMENT),
        ("purple", PURPLE),
    ];
    for (name, slot) in variables {
        let color = rgb(slot);
        css += &format!("  --{name}: {color};\n");
    }
    css + "}\n"
}

pub(crate) fn wave(column: usize) -> Color {
    let seconds = START.elapsed().as_secs_f32();
    let phase = seconds / WAVE_EVERY.as_secs_f32() - column as f32 / WAVE_COLUMNS;
    let t = (1.0 - (phase * TAU).cos()) / 2.0;

    let (_, from, _) = picked(PURPLE);
    let (_, to, _) = picked(PINK);
    let ((r1, g1, b1), (r2, g2, b2)) = (*from, *to);
    let channel = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    let (r, g, b) = (channel(r1, r2), channel(g1, g2), channel(b1, b2));
    Color::Rgb(r, g, b)
}

pub(crate) fn shimmer_step(started: Instant) -> usize {
    let steps = started.elapsed().as_millis() / SHIMMER_EVERY.as_millis();
    steps as usize
}

/// One span per grapheme, as ratatui drops a span of a zero-width character such as a joiner
pub(crate) fn shimmer(text: &str, base: Style, step: usize) -> Spans {
    let graphemes: Vec<&str> = text.graphemes(true).collect();
    let count = graphemes.len();
    let at = step % (count + SHIMMER_GAP);

    let mut spans = Vec::new();
    for (index, grapheme) in graphemes.into_iter().enumerate() {
        let style = match index.abs_diff(at) {
            0 => base.fg(FG),
            1 => base.fg(PURPLE),
            _ => base,
        };
        spans.push((grapheme.to_owned(), style));
    }
    spans
}

pub(crate) fn downgrade(cell: &mut Cell) {
    cell.fg = indexed(cell.fg);
    cell.bg = indexed(cell.bg);
}

fn indexed(color: Color) -> Color {
    let Color::Rgb(r, g, b) = color else {
        return color;
    };
    // The theme's colors have their own, which keep their hue and contrast
    let theirs = palette().iter().find(|(_, rgb, _)| *rgb == (r, g, b));
    if let Some((_, _, index)) = theirs {
        return Color::Indexed(*index);
    }

    let level = |value: u8| {
        let mut best = 0;
        for (index, step) in CUBE.iter().enumerate() {
            if step.abs_diff(value) < CUBE[best].abs_diff(value) {
                best = index;
            }
        }
        best
    };
    let (i, j, k) = (level(r), level(g), level(b));
    let cube = (CUBE[i], CUBE[j], CUBE[k]);

    // The grey ramp has 24 levels from 8 to 238 in steps of 10
    let average = (u32::from(r) + u32::from(g) + u32::from(b)) / 3;
    let grey = (average.saturating_sub(3) / 10).min(23) as usize;
    let value = (8 + grey * 10) as u8;

    let distance = |(x, y, z): (u8, u8, u8)| {
        let square = |a: u8, b: u8| u32::from(a.abs_diff(b)).pow(2);
        square(x, r) + square(y, g) + square(z, b)
    };
    let index = match distance(cube) <= distance((value, value, value)) {
        true => 16 + 36 * i + 6 * j + k,
        false => 232 + grey,
    };
    Color::Indexed(index as u8)
}

#[cfg(test)]
mod tests {
    use crate::tui::tests::app;
    use crate::tui::theme::*;
    use crate::tui::ui;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    #[test]
    fn themes_chosen() {
        let cases = [
            (Some(Theme::Light), Some((0x28, 0x2A, 0x36)), Theme::Light),
            (Some(Theme::Dark), Some((0xFF, 0xFB, 0xEB)), Theme::Dark),
            (None, Some((0xFF, 0xFB, 0xEB)), Theme::Light),
            (None, Some((0x28, 0x2A, 0x36)), Theme::Dark),
            (None, Some((0x80, 0x80, 0x80)), Theme::Light),
            (None, Some((0x7F, 0x7F, 0x7F)), Theme::Dark),
            (None, None, Theme::Dark),
        ];
        for (named, background, wanted) in cases {
            assert_eq!(
                chosen(named, background),
                wanted,
                "{named:?} {background:?}"
            );
        }
    }

    /// The screen leaves drawing with the theme's colors, which a slot showing as one of the
    /// terminal's own colors would give away
    #[test]
    fn frame_painted() {
        let mut app = app();
        app.submit_text(":mcp");
        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).expect("terminal");
        terminal
            .draw(|frame| ui::draw(frame, &mut app))
            .expect("draw");

        let buffer = terminal.backend().buffer();
        let slots = |color: Color| shade(color).is_some();
        let painted = buffer
            .content
            .iter()
            .all(|cell| !slots(cell.fg) && !slots(cell.bg));
        assert!(painted, "{buffer:?}");
        assert_eq!(buffer.content[0].bg, rgb(BG));
    }
}
