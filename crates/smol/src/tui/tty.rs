use crate::tui::{multiplexed, Answers};
use ratatui::crossterm::terminal;
use signal_hook::consts::SIGINT;
use signal_hook::low_level;
use std::fs::File;
use std::io::{self, stdout, ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};
use std::{mem, ptr};

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
const MAX_READ_BYTES: usize = 64 * 1024;
/// For a terminal to answer a query, and between reads while waiting on it
pub(crate) const REPLY_WAIT: Duration = match cfg!(test) {
    true => Duration::from_millis(50),
    false => Duration::from_secs(2),
};

/// DA1 alone, which every terminal answers in turn, so only a terminal that answers in time is
/// asked more, and one answering late puts in only this answer, which crossterm drops
const PROBE: &str = "\x1b[c";
/// The terminal's name and background, then DA1, whose answer ends the wait before a later answer
/// could be typed into the input
const NAME_QUERY: &str = "\x1b[>q\x1b]11;?\x1b\\\x1b[c";
/// Kitty graphics and Unicode placeholders, by the feature query kitty 0.50 added, then DA1, asked
/// only of a terminal that gave its name, as Terminal.app prints the strings it doesn't know
const GRAPHICS_QUERY: &str = concat!(
    "\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\",
    "\x1b_Gi=32,a=q,e=T,U=1\x1b\\",
    "\x1b[c",
);
/// What Ctrl+C sends in raw mode, where it raises no signal
const CTRL_C: u8 = 0x03;

/// An escape sequence the terminal sent
#[derive(Debug, PartialEq)]
pub(crate) struct Sequence {
    /// The byte after ESC: `[` for CSI, `]` for OSC, `P` for DCS and `_` for APC
    pub(crate) kind: u8,
    /// What follows that byte, through a CSI's final byte or up to a string's terminator
    pub(crate) body: String,
}

/// The terminal, read past crossterm, which reads it only while asked for events and would type
/// the replies into the input
pub(crate) struct Tty(File);

impl Tty {
    pub(crate) fn open() -> io::Result<Self> {
        let file = File::open("/dev/tty")?;
        Ok(Self(file))
    }

    /// Goes out on stdout, where the TUI draws
    pub(crate) fn send(&self, text: &str) -> io::Result<()> {
        let mut out = stdout();
        out.write_all(text.as_bytes())?;
        out.flush()
    }

    /// What arrives within `wait`, empty when nothing does
    pub(crate) fn receive(&self, wait: Duration) -> io::Result<Vec<u8>> {
        let fd = self.0.as_raw_fd();
        // A set holds only the first FD_SETSIZE descriptors
        if fd as usize >= libc::FD_SETSIZE {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }

        // macOS can't poll a terminal device, which select can wait on
        // SAFETY: An all-zero fd_set is a valid empty set
        let mut ready: libc::fd_set = unsafe { mem::zeroed() };
        // SAFETY: The descriptor is below FD_SETSIZE
        unsafe { libc::FD_SET(fd, &mut ready) };
        let mut timeout = libc::timeval {
            tv_sec: wait.as_secs() as libc::time_t,
            tv_usec: wait.subsec_micros() as libc::suseconds_t,
        };
        let null = ptr::null_mut();
        // SAFETY: The set and the timeout outlive the call
        let count = unsafe { libc::select(fd + 1, &mut ready, null, null, &mut timeout) };
        match count {
            0 => return Ok(Vec::new()),
            count if count < 0 => {
                let error = io::Error::last_os_error();
                return match error.kind() {
                    ErrorKind::Interrupted => Ok(Vec::new()),
                    _ => Err(error),
                };
            }
            _ => {}
        }

        let mut bytes = vec![0; MAX_READ_BYTES];
        let read = match (&self.0).read(&mut bytes) {
            Ok(read) => read,
            Err(e) if e.kind() == ErrorKind::Interrupted => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        if read == 0 {
            return Err(io::Error::from(ErrorKind::UnexpectedEof));
        }
        bytes.truncate(read);
        Ok(bytes)
    }
}

/// Raw mode while it lives, where replies arrive unechoed and without waiting for a line end, which
/// turns it off on drop and so serves only what runs before the TUI enters raw mode
pub(crate) struct Raw;

impl Raw {
    pub(crate) fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        Ok(Self)
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        terminal::disable_raw_mode().ok();
    }
}

/// Takes the sequences complete in `buffer`, and keeps only what may begin the next one
pub(crate) fn split(buffer: &mut Vec<u8>) -> Vec<Sequence> {
    let mut sequences = Vec::new();
    let mut at = 0;
    let kept = loop {
        // Bytes outside a sequence, such as keys typed meanwhile, are passed over
        let Some(found) = buffer[at..].iter().position(|&byte| byte == ESC) else {
            break buffer.len();
        };
        let start = at + found;
        let Some(&kind) = buffer.get(start + 1) else {
            break start;
        };

        let rest = &buffer[start + 2..];
        let (end, stop) = match kind {
            // Parameters and intermediates, then the final byte
            b'[' => {
                let Some(last) = rest.iter().position(|byte| !(0x20..0x40).contains(byte)) else {
                    break start;
                };
                if !(0x40..0x7f).contains(&rest[last]) {
                    at = start + 1;
                    continue;
                }
                (last + 1, last + 1)
            }
            // A string ends with ST, ESC \, or with BEL
            b']' | b'P' | b'_' => {
                let Some(last) = rest.iter().position(|&byte| byte == BEL || byte == ESC) else {
                    break start;
                };
                let terminator = match rest[last] {
                    BEL => 1,
                    _ => 2,
                };
                if last + terminator > rest.len() {
                    break start;
                }
                (last, last + terminator)
            }
            _ => {
                at = start + 1;
                continue;
            }
        };

        let body = String::from_utf8_lossy(&rest[..end]).into_owned();
        sequences.push(Sequence { kind, body });
        at = start + 2 + stop;
    };

    buffer.drain(..kept);
    sequences
}

/// Asks the terminal in raw mode, which this turns off when done, so before the TUI enters it,
/// and a Ctrl+C typed meanwhile ends smol as it would outside raw mode
pub(crate) fn asked() -> Answers {
    // Tests run in whatever terminal started them
    if cfg!(test) {
        return Answers::default();
    }
    let Ok(tty) = Tty::open() else {
        return Answers::default();
    };
    let Ok(raw) = Raw::enter() else {
        return Answers::default();
    };
    let send = |text: &str| tty.send(text);
    let receive = |wait: Duration| tty.receive(wait);
    // Multiplexers keep graphics to themselves, and GNU screen takes the query for its status line
    let graphics = !multiplexed();
    let told = answered(graphics, send, receive);
    // The signal may end smol only once raw mode is off
    drop(raw);

    match told {
        Ok(answers) => answers,
        Err(e) if e.kind() == ErrorKind::Interrupted => {
            low_level::raise(SIGINT).ok();
            Answers::default()
        }
        Err(_) => Answers::default(),
    }
}

/// What the terminal answered to `PROBE`, then to `NAME_QUERY` if it answered in time, then to
/// `GRAPHICS_QUERY` if `graphics` and it gave a name but tmux's, each up to its answer to DA1 or
/// for `REPLY_WAIT`, dropping whatever else arrives, such as keys typed meanwhile, and failing as
/// `Interrupted` on Ctrl+C
fn answered(
    graphics: bool,
    mut send: impl FnMut(&str) -> io::Result<()>,
    mut receive: impl FnMut(Duration) -> io::Result<Vec<u8>>,
) -> io::Result<Answers> {
    send(PROBE)?;

    let mut deadline = Instant::now() + REPLY_WAIT;
    let mut buffer = Vec::new();
    // Queries sent after the probe
    let mut asked = 0;
    let mut answers = Answers::default();
    'reading: loop {
        let wait = deadline.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            break;
        }
        let bytes = receive(wait)?;
        // The terminal's answers hold no control characters but ESC and BEL
        if bytes.contains(&CTRL_C) {
            return Err(io::Error::from(ErrorKind::Interrupted));
        }
        buffer.extend(bytes);

        for sequence in split(&mut buffer) {
            let body = sequence.body;
            match sequence.kind {
                b'[' if body.starts_with('?') && body.ends_with('c') => {
                    // tmux takes an APC string for the pane's title, which its status line shows
                    let titles = answers.name.starts_with("tmux ");
                    let named = !answers.name.is_empty();
                    let next = match asked {
                        0 => NAME_QUERY,
                        1 if graphics && named && !titles => GRAPHICS_QUERY,
                        _ => break 'reading,
                    };
                    send(next)?;
                    asked += 1;
                    deadline = Instant::now() + REPLY_WAIT;
                }
                b']' => {
                    if let Some(text) = body.strip_prefix("11;") {
                        answers.background = color(text);
                    }
                }
                b'P' => {
                    if let Some(text) = body.strip_prefix(">|") {
                        answers.name = text.to_owned();
                    }
                }
                b'_' => {
                    let Some(reply) = body.strip_prefix('G') else {
                        continue;
                    };
                    let (keys, message) = reply.split_once(';').unwrap_or((reply, ""));
                    let keys: Vec<&str> = keys.split(',').collect();
                    if keys.contains(&"i=31") {
                        answers.graphics = message == "OK";
                    }
                    // A terminal that doesn't know feature queries leaves out `e`
                    if keys.contains(&"i=32") && keys.contains(&"e=T") {
                        answers.placeholders = Some(keys.contains(&"U=1"));
                    }
                }
                _ => {}
            }
        }
    }

    Ok(answers)
}

/// The color in an answer to OSC 11, one to four hex digits for each of red, green and blue, and
/// for alpha after them in `rgba:`
fn color(text: &str) -> Option<(u8, u8, u8)> {
    let channels = text.strip_prefix("rgb:");
    let channels = channels.or_else(|| text.strip_prefix("rgba:"))?;
    let mut values = Vec::new();
    for channel in channels.split('/') {
        let digits = channel.len();
        if !(1..=4).contains(&digits) {
            return None;
        }
        let value = u32::from_str_radix(channel, 16).ok()?;
        let most = (1 << (4 * digits)) - 1;
        let scaled = (value * 255 + most / 2) / most;
        values.push(scaled as u8);
    }

    let [red, green, blue, ..] = values[..] else {
        return None;
    };
    Some((red, green, blue))
}

#[cfg(test)]
mod tests {
    use crate::tui::tty::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::thread;

    const TAKEN: &str = "\x1b_Gi=31;OK\x1b\\";
    const DA1: &str = "\x1b[?62;22;52c";
    const AFTER: &str = "\x1b[B";
    const DARK: &str = "\x1b]11;rgb:2828/2a2a/3636\x07";

    fn named(text: &str) -> String {
        format!("typed naïve café\x1bP>|{text}\x1b\\{DARK}{DA1}")
    }

    fn featured(keys: &str) -> String {
        format!("\x1b_Gi=32{keys};OK\x1b\\")
    }

    fn told(name: &str, graphics: bool, placeholders: Option<bool>) -> Answers {
        let background = (!name.is_empty()).then_some((0x28, 0x2A, 0x36));
        Answers {
            name: name.to_owned(),
            background,
            graphics,
            placeholders,
        }
    }

    /// The terminal answers each query as it arrives, whole or a byte at a time, and DA1's answer
    /// to the last query ends the reading, so the arrow key after it stays unread
    #[test]
    fn terminals_answered() {
        let unfeatured = format!("{TAKEN}{}", featured(""));
        let refused = "\x1b_Gi=31;EINVAL:bad\x1b\\".to_owned();
        let all = vec![PROBE, NAME_QUERY, GRAPHICS_QUERY];
        let unnamed = vec![PROBE, NAME_QUERY];
        let kitty = named("kitty(0.36.4)");
        let cases = [
            (
                named("kitty(0.50.1)"),
                featured(",e=T,C=1,U=1"),
                true,
                told("kitty(0.50.1)", false, Some(true)),
                all.clone(),
            ),
            (
                kitty.clone(),
                unfeatured.clone(),
                true,
                told("kitty(0.36.4)", true, None),
                all.clone(),
            ),
            (
                kitty.clone(),
                refused,
                true,
                told("kitty(0.36.4)", false, None),
                all.clone(),
            ),
            (
                named("ghostty 1.3.0"),
                format!("{TAKEN}{}", featured(",e=T")),
                true,
                told("ghostty 1.3.0", true, Some(false)),
                all,
            ),
            (
                kitty,
                unfeatured,
                false,
                told("kitty(0.36.4)", false, None),
                unnamed.clone(),
            ),
            (
                named("tmux 3.4"),
                TAKEN.to_owned(),
                true,
                told("tmux 3.4", false, None),
                unnamed.clone(),
            ),
            (
                DA1.to_owned(),
                TAKEN.to_owned(),
                true,
                Answers::default(),
                unnamed,
            ),
            (
                String::new(),
                String::new(),
                true,
                Answers::default(),
                vec![PROBE],
            ),
        ];

        for (name, graphics, asking, wanted, queries) in cases {
            let probed = match name.is_empty() {
                true => String::new(),
                false => DA1.to_owned(),
            };
            for size in [usize::MAX, 1] {
                let pending = RefCell::new(VecDeque::new());
                let mut sent = Vec::new();
                let send = |text: &str| {
                    let answer = match text {
                        PROBE => probed.clone(),
                        NAME_QUERY => name.clone(),
                        _ => format!("{graphics}{DA1}{AFTER}"),
                    };
                    pending.borrow_mut().extend(answer.into_bytes());
                    sent.push(text.to_owned());
                    Ok(())
                };
                let receive = |wait: Duration| -> io::Result<Vec<u8>> {
                    let mut pending = pending.borrow_mut();
                    if pending.is_empty() {
                        thread::sleep(wait);
                    }
                    let count = size.min(pending.len());
                    Ok(pending.drain(..count).collect())
                };

                let answers = answered(asking, send, receive).expect("answered");
                assert_eq!(answers, wanted, "{name:?} {graphics:?} {size}");
                assert_eq!(sent, queries, "{name:?}");
                if queries.contains(&GRAPHICS_QUERY) && size == 1 {
                    assert_eq!(pending.borrow().len(), AFTER.len(), "{name:?}");
                }
            }
        }
    }

    /// Ctrl+C typed while the terminal keeps quiet ends the asking at once
    #[test]
    fn interrupt_stops_asking() {
        let mut typed = ["naïve café\x03"].into_iter();
        let send = |_: &str| Ok(());
        let receive = |_: Duration| -> io::Result<Vec<u8>> {
            let bytes = typed.next().unwrap_or_default();
            Ok(bytes.as_bytes().to_vec())
        };

        let answers = answered(true, send, receive);
        let kind = answers.map_err(|e| e.kind());
        assert_eq!(kind, Err(ErrorKind::Interrupted));
    }

    /// Terminals scale their channels to one to four hex digits
    #[test]
    fn colors_read() {
        let cases = [
            ("rgb:ffff/fbfb/ebeb", Some((255, 251, 235))),
            ("rgb:28/2a/36", Some((40, 42, 54))),
            ("rgb:f/0/8", Some((255, 0, 136))),
            ("rgb:fff/800/000", Some((255, 128, 0))),
            ("rgba:0000/ffff/0000/ffff", Some((0, 255, 0))),
            ("rgb:12345/0/0", None),
            ("rgb:café/0/0", None),
            ("rgb:ff/ff", None),
            ("#fffbeb", None),
        ];
        for (text, wanted) in cases {
            assert_eq!(color(text), wanted, "{text}");
        }
    }
}
