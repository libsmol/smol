use ratatui::crossterm::terminal;
use std::fs::File;
use std::io::{self, stdout, ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use std::{mem, ptr};

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
const MAX_READ_BYTES: usize = 64 * 1024;
/// For a terminal to answer a query, and between reads while waiting on it
pub(crate) const REPLY_WAIT: Duration = match cfg!(test) {
    true => Duration::from_millis(50),
    false => Duration::from_secs(2),
};

/// The terminal gave its name when smol started, which Terminal.app, printing the questions it
/// doesn't know, never does
static NAMED: AtomicBool = AtomicBool::new(false);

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

/// For the host to call once it asked the terminal, before anything asks `named`
pub(crate) fn set_named(named: bool) {
    NAMED.store(named, Ordering::Relaxed);
}

pub(crate) fn named() -> bool {
    NAMED.load(Ordering::Relaxed)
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
