use crate::tui::remote;
use arboard::{Clipboard, Error};
use image::{ImageFormat, RgbaImage};
use std::io::Cursor;

const NO_IMAGE: &str = "clipboard: no image";
pub(crate) const UNREACHABLE: &str =
    "clipboard: unreachable from here; smol web takes images pasted in a browser";
const UNREADABLE: &str = "clipboard: image unreadable";

/// The image on the user's clipboard
pub(crate) fn image() -> Result<Vec<u8>, String> {
    // Over SSH this machine's clipboard is someone else's or nobody's
    let read = match remote() {
        true => terminal::image().or_else(system),
        false => system().or_else(terminal::image),
    };
    read.unwrap_or_else(|| Err(UNREACHABLE.to_owned()))
}

/// None when this machine has no clipboard to read, as over SSH without a display
pub(crate) fn system() -> Option<Result<Vec<u8>, String>> {
    let mut clipboard = Clipboard::new().ok()?;
    let read = clipboard.get_image();
    let image = match read {
        Ok(image) => image,
        Err(Error::ClipboardNotSupported) => return None,
        Err(Error::ContentNotAvailable) => return Some(Err(NO_IMAGE.to_owned())),
        Err(Error::ClipboardOccupied) => {
            let busy = "clipboard: held by another program".to_owned();
            return Some(Err(busy));
        }
        Err(Error::Unknown { description }) => {
            let failed = format!("clipboard: {description}");
            return Some(Err(failed));
        }
        Err(_) => return Some(Err(UNREADABLE.to_owned())),
    };

    let width = image.width as u32;
    let height = image.height as u32;
    let bytes = image.bytes.into_owned();
    let Some(pixels) = RgbaImage::from_raw(width, height, bytes) else {
        return Some(Err(UNREADABLE.to_owned()));
    };
    Some(png(&pixels))
}

fn png(pixels: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut png = Cursor::new(Vec::new());
    let written = pixels.write_to(&mut png, ImageFormat::Png);
    match written {
        Ok(()) => Ok(png.into_inner()),
        Err(e) => Err(format!("clipboard: {e}")),
    }
}

/// Windows hands smol console events, not the terminal's bytes, so no reply can be read
#[cfg(not(unix))]
mod terminal {
    pub(crate) fn image() -> Option<Result<Vec<u8>, String>> {
        None
    }
}

/// Reads the clipboard of the terminal's machine through OSC 5522, which works over SSH
#[cfg(unix)]
mod terminal {
    use crate::chat::IMAGE_FORMATS;
    use crate::tui::clipboard::{png, NO_IMAGE, UNREADABLE};
    use crate::tui::tty::{self, Tty, REPLY_WAIT};
    use crate::tui::{answers, multiplexed};
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use image::ImageFormat;
    use reaper::cause;
    use std::collections::VecDeque;
    use std::io;
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    /// Asks whether the terminal knows OSC 5522
    const QUERY: &str = "\x1b[?5522$p";
    /// Lists the clipboard's MIME types, which terminals do without asking the user
    const LIST: &str = "\x1b]5522;type=read;Lg==\x1b\\";
    /// "smol", the name the terminal shows when it asks the user
    const NAME: &str = "c21vbA==";
    /// How the body of a reply to `LIST` or a read begins
    const OSC_START: &str = "5522;";
    /// How the body of the answer to `QUERY` begins
    const MODE_START: &str = "?5522;";

    /// Lets the user allow every read of this run at once
    static PASSWORD: OnceLock<String> = OnceLock::new();

    #[derive(Debug, PartialEq)]
    enum Reply {
        /// Whether the terminal knows the mode
        Mode(bool),
        /// With the payload still in base64
        Read {
            status: String,
            mime: String,
            payload: String,
        },
    }

    /// None when the terminal can't pass its clipboard on
    pub(crate) fn image() -> Option<Result<Vec<u8>, String>> {
        // A terminal that gave no name may print the query, as Terminal.app does
        let named = answers().is_some_and(|told| !told.name.is_empty());
        if multiplexed() || !named {
            return None;
        }
        let tty = Tty::open().ok()?;

        let send = |text: &str| tty.send(text);
        // Reads past the event reader, which reads nothing while the app handles a key
        let receive = |wait: Duration| tty.receive(wait);
        let read = exchanged(send, receive);
        read.transpose()
    }

    /// None when the terminal doesn't know OSC 5522, else lists the clipboard's types and reads
    /// the first image type among them, dropping whatever else arrives, such as keys typed meanwhile
    fn exchanged(
        mut send: impl FnMut(&str) -> io::Result<()>,
        mut receive: impl FnMut(Duration) -> io::Result<Vec<u8>>,
    ) -> Result<Option<Vec<u8>>, String> {
        let failed = |e: io::Error| {
            let reason = cause(&e);
            format!("clipboard: {reason}")
        };

        let mut buffer = Vec::new();
        let mut ready = VecDeque::new();
        // Without a deadline it waits as long as the terminal takes
        let mut next = |deadline: Option<Instant>| -> Result<Option<Reply>, String> {
            loop {
                if let Some(reply) = ready.pop_front() {
                    return Ok(Some(reply));
                }
                let wait = match deadline {
                    Some(deadline) => deadline.saturating_duration_since(Instant::now()),
                    None => REPLY_WAIT,
                };
                if wait.is_zero() {
                    return Ok(None);
                }
                let bytes = receive(wait).map_err(failed)?;
                buffer.extend(bytes);
                let replies = parsed(&mut buffer);
                ready.extend(replies);
            }
        };

        // crossterm types out a reply that comes after smol stopped waiting, so only a terminal
        // that said it knows the mode is asked, and then waited for to the end
        send(QUERY).map_err(failed)?;
        let deadline = Instant::now() + REPLY_WAIT;
        let known = loop {
            match next(Some(deadline))? {
                None => return Ok(None),
                Some(Reply::Mode(known)) => break known,
                Some(Reply::Read { .. }) => {}
            }
        };
        if !known {
            return Ok(None);
        }

        let mut answer = |wanted: &str| -> Result<Vec<u8>, String> {
            let mut data = Vec::new();
            loop {
                let Some(Reply::Read {
                    status,
                    mime,
                    payload,
                }) = next(None)?
                else {
                    continue;
                };
                match status.as_str() {
                    "OK" => {}
                    "DATA" if mime == wanted => {
                        let Ok(part) = STANDARD.decode(payload) else {
                            return Err(UNREADABLE.to_owned());
                        };
                        data.extend(part);
                    }
                    "DATA" => {}
                    "DONE" => return Ok(data),
                    "EPERM" => return Err("clipboard: reading it was refused".to_owned()),
                    "EBUSY" => return Err("clipboard: the terminal is busy".to_owned()),
                    _ => return Err("clipboard: the terminal can't read it".to_owned()),
                }
            }
        };

        send(LIST).map_err(failed)?;
        let listed = answer(".")?;
        let listed = String::from_utf8_lossy(&listed);
        let offered: Vec<&str> = listed.split_whitespace().collect();
        // macOS apps such as WeChat copy images only as TIFF, which smol pastes as PNG
        let mut formats = IMAGE_FORMATS.into_iter().chain([ImageFormat::Tiff]);
        let found = formats.find(|format| offered.contains(&format.to_mime_type()));
        let Some(format) = found else {
            return Err(NO_IMAGE.to_owned());
        };
        let mime = format.to_mime_type();

        let made = || {
            let mut bytes = [0; 16];
            getrandom::fill(&mut bytes).ok();
            STANDARD.encode(bytes)
        };
        let secret = PASSWORD.get_or_init(made);
        let password = STANDARD.encode(secret);
        let encoded = STANDARD.encode(mime);
        let asked = format!("\x1b]5522;type=read:name={NAME}:pw={password};{encoded}\x1b\\");
        send(&asked).map_err(failed)?;
        let image = answer(mime)?;
        if image.is_empty() {
            return Err(NO_IMAGE.to_owned());
        }
        if IMAGE_FORMATS.contains(&format) {
            return Ok(Some(image));
        }

        let decoded = image::load_from_memory_with_format(&image, format);
        let Ok(decoded) = decoded else {
            return Err(UNREADABLE.to_owned());
        };
        let pixels = decoded.to_rgba8();
        png(&pixels).map(Some)
    }

    /// Takes the replies complete in `buffer`, and keeps only what may begin the next one
    fn parsed(buffer: &mut Vec<u8>) -> Vec<Reply> {
        let mut replies = Vec::new();
        for sequence in tty::split(buffer) {
            let body = sequence.body.as_str();
            match sequence.kind {
                b'[' => {
                    let mode = body.strip_prefix(MODE_START);
                    let Some(mode) = mode.and_then(|rest| rest.strip_suffix("$y")) else {
                        continue;
                    };
                    let known = !matches!(mode, "0" | "4");
                    replies.push(Reply::Mode(known));
                }
                b']' => {
                    let Some(inside) = body.strip_prefix(OSC_START) else {
                        continue;
                    };
                    let (metadata, payload) = inside.split_once(';').unwrap_or((inside, ""));
                    let mut read = false;
                    let mut status = String::new();
                    let mut mime = String::new();
                    for pair in metadata.split(':') {
                        match pair.split_once('=') {
                            Some(("type", "read")) => read = true,
                            Some(("status", value)) => status = value.to_owned(),
                            Some(("mime", value)) => {
                                let decoded = STANDARD.decode(value).unwrap_or_default();
                                mime = String::from_utf8_lossy(&decoded).into_owned();
                            }
                            _ => {}
                        }
                    }
                    if read {
                        let payload = payload.to_owned();
                        replies.push(Reply::Read {
                            status,
                            mime,
                            payload,
                        });
                    }
                }
                _ => {}
            }
        }

        replies
    }

    #[cfg(test)]
    mod tests {
        use crate::tui::clipboard::terminal::{exchanged, LIST, QUERY};
        use crate::tui::clipboard::NO_IMAGE;
        use base64::engine::general_purpose::STANDARD;
        use base64::Engine;
        use image::{ImageFormat, Rgba, RgbaImage};
        use std::io::{self, Cursor};
        use std::thread;
        use std::time::Duration;

        const KNOWN: &str = "\x1b[?5522;1$y";

        /// What the terminal answers, a byte at a time when `split`, and what smol sent it
        fn exchange(
            answers: &[String],
            split: bool,
        ) -> (Result<Option<Vec<u8>>, String>, Vec<String>) {
            let bytes = answers.concat().into_bytes();
            let size = match split {
                true => 1,
                false => bytes.len().max(1),
            };
            let mut chunks = bytes.chunks(size);
            let mut sent = Vec::new();
            let send = |text: &str| {
                sent.push(text.to_owned());
                Ok(())
            };
            let receive = |wait: Duration| -> io::Result<Vec<u8>> {
                let Some(chunk) = chunks.next() else {
                    thread::sleep(wait);
                    return Ok(Vec::new());
                };
                Ok(chunk.to_vec())
            };
            let read = exchanged(send, receive);
            (read, sent)
        }

        fn read(status: &str, mime: &str, payload: &[u8]) -> String {
            let mime = STANDARD.encode(mime);
            let payload = STANDARD.encode(payload);
            format!("\x1b]5522;type=read:status={status}:mime={mime};{payload}\x1b\\")
        }

        fn listed(types: &str) -> Vec<String> {
            let types = types.as_bytes();
            vec![
                KNOWN.to_owned(),
                read("OK", "", b""),
                read("DATA", ".", types),
                read("DONE", "", b""),
            ]
        }

        /// Keys typed meanwhile and replies cut anywhere are passed over
        #[test]
        fn image_read() {
            let png = "\u{89}PNG café naïve".as_bytes();
            let mut answers = vec!["typed café".to_owned()];
            answers.extend(listed("text/plain image/png"));
            answers.push("\x1b[A".to_owned());
            answers.push(read("OK", "", b""));
            answers.push(read("DATA", "image/png", &png[..7]));
            answers.push(read("DATA", "image/png", &png[7..]));
            answers.push(read("DONE", "", b""));

            for split in [false, true] {
                let (image, sent) = exchange(&answers, split);
                assert_eq!(image, Ok(Some(png.to_vec())));
                assert_eq!(sent[..2], [QUERY, LIST]);
                let mime = STANDARD.encode("image/png");
                assert!(sent[2].ends_with(&format!(";{mime}\x1b\\")), "{sent:?}");
            }
        }

        /// A TIFF-only clipboard, as WeChat leaves one, is read and pasted as PNG
        #[test]
        fn tiff_converted() {
            let pixels =
                RgbaImage::from_fn(3, 2, |x, y| Rgba([x as u8 * 80, y as u8 * 120, 7, 255]));
            let mut tiff = Cursor::new(Vec::new());
            pixels.write_to(&mut tiff, ImageFormat::Tiff).expect("tiff");
            let tiff = tiff.into_inner();
            let mut answers = listed("text/plain image/tiff");
            answers.push(read("OK", "", b""));
            answers.push(read("DATA", "image/tiff", &tiff));
            answers.push(read("DONE", "", b""));

            let (image, sent) = exchange(&answers, false);
            let image = image.expect("read").expect("image");
            let decoded = image::load_from_memory_with_format(&image, ImageFormat::Png);
            assert_eq!(decoded.expect("png").to_rgba8(), pixels);
            let mime = STANDARD.encode("image/tiff");
            assert!(sent[2].ends_with(&format!(";{mime}\x1b\\")), "{sent:?}");
        }

        #[test]
        fn mode_unknown() {
            for answer in ["\x1b[?5522;0$y", "\x1b[?5522;4$y", ""] {
                let answers = [answer.to_owned()];
                let (image, sent) = exchange(&answers, false);
                assert_eq!(image, Ok(None));
                assert_eq!(sent, [QUERY]);
            }
        }

        #[test]
        fn reads_refused() {
            let answers = listed("text/plain text/html");
            let (image, _) = exchange(&answers, false);
            assert_eq!(image, Err(NO_IMAGE.to_owned()));

            let mut answers = listed("image/png");
            answers.push(read("EPERM", "", b""));
            let (image, _) = exchange(&answers, false);
            assert!(
                image.as_ref().is_err_and(|error| error != NO_IMAGE),
                "{image:?}"
            );
        }
    }
}
