use crate::chat::Session;
use crate::conversation::Tokens;
use crate::tui::app::App;
use crate::tui::desktop::{Desktop, Local};
use crate::tui::screen::Screen;
use anyhow::Result;
use ratatui::style::{Modifier, Style};
#[cfg(unix)]
use signal_hook::consts::{SIGINT, SIGTERM};
#[cfg(unix)]
use signal_hook::{flag, low_level};
use std::env;
use std::ffi::OsString;
use std::fmt;
use std::io::stdout;
#[cfg(unix)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

mod app;
mod clipboard;
mod desktop;
mod diagram;
mod draft;
mod highlight;
mod markdown;
mod picture;
mod render;
mod screen;
mod select;
mod theme;
mod transcript;
#[cfg(unix)]
mod tty;
mod ui;
pub(crate) mod web;

pub(crate) use crate::tui::theme::Theme;

const POLL_EVERY: Duration = Duration::from_millis(30);

const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
const SPIN_EVERY: Duration = Duration::from_millis(80);

/// Terminals draw DIM differently and some ignore it entirely
pub(crate) const DIM: Style = Style::new().fg(theme::COMMENT);
pub(crate) const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);
pub(crate) const ACCENT: Style = Style::new().fg(theme::PURPLE);
pub(crate) const STRONG: Style = BOLD.fg(theme::PINK);
pub(crate) const HEADING: Style = BOLD.fg(theme::PURPLE);
pub(crate) const RED: Style = Style::new().fg(theme::RED);
pub(crate) const YELLOW: Style = Style::new().fg(theme::YELLOW);
pub(crate) const BORDER: Style = Style::new().fg(theme::LINE);
/// Text the user selected, in the transcript or the input
pub(crate) const SELECTED: Style = Style::new().bg(theme::LINE);

pub(crate) type Spans = Vec<(String, Style)>;

pub(crate) fn spinner(since: Instant) -> char {
    let frames = since.elapsed().as_millis() / SPIN_EVERY.as_millis();
    SPINNER[frames as usize % SPINNER.len()]
}

/// Cuts with … to at most `width` columns
pub(crate) fn clipped(text: &str, width: usize) -> String {
    let long = text.width() > width;
    let room = match long {
        true => width.saturating_sub(1),
        false => width,
    };

    let mut kept = String::new();
    let mut used = 0;
    for grapheme in text.graphemes(true) {
        let w = grapheme.width();
        if used + w > room {
            break;
        }
        kept.push_str(grapheme);
        used += w;
    }

    if long && width > 0 {
        kept.push('…');
    }
    kept
}

/// Cuts with … or pads with spaces to exactly `width` columns
pub(crate) fn fitted(text: &str, width: usize) -> String {
    let kept = clipped(text, width);
    let gap = width.saturating_sub(kept.width());
    let padding = " ".repeat(gap);
    kept + &padding
}

pub(crate) fn joined(spans: &[(String, Style)]) -> String {
    spans.iter().map(|(text, _)| text.as_str()).collect()
}

/// Tabs count as zero width when wrapping and are filtered out when drawing
pub(crate) fn widened(text: &str) -> String {
    text.replace('\t', "    ")
}

impl fmt::Display for Tokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let input = kilo(self.input);
        let output = kilo(self.output);
        write!(f, "⇡{input} ⇣{output}")
    }
}

pub(crate) fn kilo(n: u64) -> String {
    if n < 1000 {
        return n.to_string();
    }

    let mut value = n as f64 / 1000.0;
    let mut unit = "k";
    if value >= 999.5 {
        value /= 1000.0;
        unit = "M";
    }

    // Thresholds apply to the rounded value or a carry would add a digit
    let decimals = match value {
        value if value < 9.995 => 2,
        value if value < 99.95 => 1,
        _ => 0,
    };

    let value = format!("{value:.decimals$}");
    let value = match value.contains('.') {
        true => value.trim_end_matches('0').trim_end_matches('.'),
        false => &value,
    };
    format!("{value}{unit}")
}

/// Inside a multiplexer, which keeps graphics and notifications to itself unless set up to pass
/// them through
pub(crate) fn multiplexed() -> bool {
    let names = ["TMUX", "STY", "ZELLIJ"].map(env::var_os);
    names.iter().any(Option::is_some)
}

/// Over SSH, where this machine's clipboard and desktop are not the user's
pub(crate) fn remote() -> bool {
    let names = ["SSH_TTY", "SSH_CONNECTION"].map(env::var_os);
    names.iter().any(Option::is_some)
}

/// What the terminal told of itself when smol started, empty where it wasn't asked
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Answers {
    /// What it named itself in XTVERSION, empty when it gave no name
    pub(crate) name: String,
    /// Its background, as it answered OSC 11
    pub(crate) background: Option<(u8, u8, u8)>,
    /// It took a Kitty graphics query
    pub(crate) graphics: bool,
    /// Whether it shows Unicode placeholders, as the feature query kitty 0.50 added tells, which
    /// a terminal that doesn't know the query leaves unanswered
    pub(crate) placeholders: Option<bool>,
}

static ANSWERS: OnceLock<Answers> = OnceLock::new();

/// Asks the terminal once, which must come before the TUI enters raw mode, while Windows hands
/// smol console events instead of the terminal's replies and is told nothing
pub(crate) fn ask() -> &'static Answers {
    #[cfg(unix)]
    let asking = tty::asked;
    #[cfg(not(unix))]
    let asking = Answers::default;
    ANSWERS.get_or_init(asking)
}

/// What `ask` was told, None before it asked
#[cfg(unix)]
pub(crate) fn answers() -> Option<&'static Answers> {
    ANSWERS.get()
}

/// What shows the TUI and passes on its input
pub(crate) trait Host {
    /// Whether the app asking to quit ends it, where a host may instead let go of only the device that asked
    fn quits(&mut self, _app: &mut App) -> bool {
        true
    }
    /// Shows the app, once on every turn of the loop
    fn show(&mut self, app: &mut App) -> Result<()>;
    /// Hands the app the input that arrives within `wait`
    fn listen(&mut self, app: &mut App, wait: Duration) -> Result<()>;
}

/// Catches the signals that end smol, so the session closes and saves first, and a second one
/// ends smol at once
#[derive(Default)]
pub(crate) struct Ending {
    ended: Arc<AtomicBool>,
    #[cfg(unix)]
    signal: Arc<AtomicUsize>,
}

impl Ending {
    pub(crate) fn catch() -> Self {
        let ending = Self::default();
        // Registered before the flags, the shutdown ends smol only on a second signal
        #[cfg(unix)]
        for signal in [SIGINT, SIGTERM] {
            flag::register_conditional_shutdown(signal, 1, Arc::clone(&ending.ended)).ok();
            flag::register(signal, Arc::clone(&ending.ended)).ok();
            flag::register_usize(signal, Arc::clone(&ending.signal), signal as usize).ok();
        }
        ending
    }

    pub(crate) fn ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }

    /// Ends smol by the signal that was caught, as that signal would have
    fn resend(&self) {
        #[cfg(unix)]
        if self.ended() {
            let signal = self.signal.load(Ordering::Relaxed);
            low_level::emulate_default_handler(signal as i32).ok();
        }
    }
}

pub(crate) fn drive(app: &mut App, host: &mut impl Host, ending: &Ending) -> Result<()> {
    while !ending.ended() {
        if app.quit && host.quits(app) {
            break;
        }
        host.show(app)?;

        let now = Instant::now();
        let wait = match app.scroll_at {
            // Out of date entries are laid out a slice at a time between events
            _ if app.transcript.outdated() => Duration::ZERO,
            Some(at) => at.saturating_duration_since(now).min(POLL_EVERY),
            None => POLL_EVERY,
        };
        host.listen(app, wait)?;

        app.pump();
    }
    Ok(())
}

/// `theme` overrides the one the terminal's background asks for
pub(crate) fn run(
    command: &[OsString],
    model: Option<String>,
    resume: Option<&str>,
    task: Option<String>,
    theme: Option<Theme>,
) -> Result<()> {
    let answers = ask();
    let chosen = theme::chosen(theme, answers.background);
    theme::set(chosen);
    let kitty = picture::shown(answers);
    let mut app = start(command, model, resume, kitty, Box::new(Local))?;
    if let Some(task) = task.filter(|task| !task.is_empty()) {
        app.submit_text(&task);
    }

    let ending = Ending::catch();
    let mut screen = Screen::enter()?;
    drive(&mut app, &mut screen, &ending)?;
    finish(app, screen, kitty, &ending);
    Ok(())
}

/// Opens the session and the app that shows it, with pictures drawn as Kitty images when `kitty`
pub(crate) fn start(
    command: &[OsString],
    model: Option<String>,
    resume: Option<&str>,
    kitty: bool,
    desktop: Box<dyn Desktop>,
) -> Result<App> {
    picture::set_kitty(kitty);
    let session = Session::start(command, model, resume, kitty)?;
    let mut app = App::new(session, desktop);
    if resume.is_some() {
        app.show_session();
    }
    Ok(app)
}

/// Says goodbye once the host gave the terminal back, then lets libsmol save before a caught
/// signal ends smol
pub(crate) fn finish(app: App, host: impl Host, kitty: bool, ending: &Ending) {
    // The terminal keeps the images it was sent after smol exits unless they are deleted,
    // as placeholders don't count as placements on screen
    picture::clear();
    if kitty {
        picture::send(&mut stdout(), &[]).ok();
    }
    drop(host);

    if let Some(line) = app.session.parting() {
        println!("{line}");
    }
    drop(app);
    ending.resend();
}

#[cfg(test)]
mod tests {
    use crate::tests::fake;
    use crate::tui::*;
    use image::{ImageBuffer, Rgba, RgbaImage};
    use std::path::PathBuf;
    use std::{env, fs, process};

    pub(crate) fn app() -> App {
        let agent = fake();
        let session = Session::start(&agent, None, None, false).expect("start");
        App::new(session, Box::new(Local))
    }

    /// A PNG `width` by `height` pixels, red above and blue below, in a folder of its own
    pub(crate) fn written(name: &str, width: u32, height: u32) -> PathBuf {
        let painted = |_: u32, y: u32| match y < height / 2 {
            true => Rgba([255, 0, 0, 255]),
            false => Rgba([0, 0, 255, 255]),
        };
        let pixels: RgbaImage = ImageBuffer::from_fn(width, height, painted);
        let dir = env::temp_dir().join(format!("smol-picture-{name}-{}", process::id()));
        fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("café.png");
        pixels.save(&path).expect("save");
        path
    }
}
