use crate::chat::image_placeholder;
use crate::tui::{DIM, SELECTED};
use ratatui::style::Style;
use ratatui_textarea::{CursorMove, DataCursor, TextArea, WrapMode};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

const MAX_UNFOLDED_LINES: usize = 5;
pub(crate) const MAX_UNFOLDED_CHARS: usize = 1000;

/// What the user writes in the input box
pub(crate) struct Draft {
    pub(crate) area: TextArea<'static>,
    /// The leading ! is not in `area`, and `whole` gives it back
    pub(crate) shell: bool,
    /// The first screen row the box shows, which goes back to 0 whenever `area` is replaced
    pub(crate) top: u16,
    /// The columns the box wraps at as the last frame laid it out, or 0 before one did
    pub(crate) width: u16,
    /// The k-th item is the original text of placeholder #k
    pastes: Vec<String>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            area: input_box(""),
            shell: false,
            top: 0,
            width: 0,
            pastes: Vec::new(),
        }
    }
}

impl Draft {
    /// Without the leading ! of a shell command
    pub(crate) fn text(&self) -> String {
        self.area.lines().join("\n")
    }

    pub(crate) fn whole(&self) -> String {
        let text = self.text();
        match self.shell {
            true => format!("!{text}"),
            false => text,
        }
    }

    /// The whole text with each paste in place of its placeholder
    pub(crate) fn expanded(&self) -> String {
        let mut text = self.whole();
        // A later paste may contain the placeholder of an earlier one
        for (index, paste) in self.pastes.iter().enumerate().rev() {
            let shown = placeholder(index + 1, paste);
            text = text.replace(&shown, paste);
        }
        text
    }

    /// Screen rows the text takes, with the row a spilled cursor shows on
    pub(crate) fn rows(&self) -> usize {
        let lines = self.area.lines().iter();
        let rows: usize = lines.map(|line| self.wrapped(line).rows).sum();
        rows + usize::from(self.spilled())
    }

    /// The cursor sits right after the last glyph of a full last row, and shows at the start of a
    /// blank row below it
    pub(crate) fn spilled(&self) -> bool {
        self.spill().is_some()
    }

    /// Moves a spilled cursor up to the start of the full row it follows, keeping or dropping the
    /// selection as the textarea does when the cursor moves up a row with or without `shift`
    pub(crate) fn climb(&mut self, shift: bool) {
        let Some((row, col)) = self.spill() else {
            return;
        };
        if !shift {
            self.area.cancel_selection();
        } else if !self.area.is_selecting() {
            self.area.start_selection();
        }

        let row = u16::try_from(row).unwrap_or(u16::MAX);
        let col = u16::try_from(col).unwrap_or(u16::MAX);
        self.area.move_cursor(CursorMove::Jump(row, col));
    }

    /// Where the full row the cursor spilled from starts, as a line and a column in chars
    fn spill(&self) -> Option<(usize, usize)> {
        let DataCursor(row, col) = self.area.cursor();
        let lines = self.area.lines();
        let line = &lines[row];
        // Below any other line the next row holds text
        if row + 1 < lines.len() || col < line.chars().count() {
            return None;
        }

        let wrap = self.wrapped(line);
        let width = usize::from(self.width);
        let full = width > 0 && wrap.used >= width;
        full.then_some((row, wrap.last))
    }

    fn wrapped(&self, line: &str) -> Wrap {
        let width = usize::from(self.width.max(1));
        let tab = usize::from(self.area.tab_length());
        wrap(line, width, tab)
    }

    /// Where the cursor is in `text`, where a newline counts as one character
    pub(crate) fn cursor(&self) -> usize {
        let DataCursor(row, col) = self.area.cursor();
        let above = self.area.lines()[..row].iter();
        above.map(|line| line.chars().count() + 1).sum::<usize>() + col
    }

    /// A leading ! makes it a shell command
    pub(crate) fn replace(&mut self, text: &str) {
        let command = shell_command(text);
        self.shell = command.is_some();
        let text = command.unwrap_or(text);
        self.rewrite(text, None);
    }

    /// Takes a ! typed or pasted at the start as the start of a shell command
    pub(crate) fn take_bang(&mut self) {
        let text = self.text();
        let Some(command) = shell_command(&text).filter(|_| !self.shell) else {
            return;
        };

        let taken = text.chars().count() - command.chars().count();
        let cursor = self.cursor().saturating_sub(taken);
        self.shell = true;
        self.rewrite(command, Some(cursor));
    }

    /// A partly edited placeholder can't be expanded back, so a deletion removes it whole and an
    /// insertion inside moves after it, for pastes and for the `images` pasted by number
    pub(crate) fn edit<'a>(
        &mut self,
        change: impl FnOnce(&mut TextArea<'static>) -> bool,
        images: impl Iterator<Item = &'a usize>,
    ) -> bool {
        let before = self.text();
        let old_cursor = self.cursor();
        if !change(&mut self.area) {
            return false;
        }

        let after = self.text();
        let new_cursor = self.cursor();

        // The edit lies between the unchanged ends,
        // and repeated characters can carry the common prefix past it
        let old: Vec<char> = before.chars().collect();
        let new: Vec<char> = after.chars().collect();
        let same = |(a, b): &(&char, &char)| a == b;
        let head = old.iter().zip(&new).take_while(same).count();
        let head = head.min(old_cursor).min(new_cursor);
        let rest = old.len().min(new.len()) - head;
        let ends = old.iter().rev().zip(new.iter().rev());
        let tail = ends.take(rest).take_while(same).count();
        let edited = (head, old.len() - tail);
        let (mut start, mut end) = edited;

        let mut placeholders = Vec::new();
        for (index, paste) in self.pastes.iter().enumerate() {
            let shown = placeholder(index + 1, paste);
            placeholders.push(shown);
        }
        for &number in images {
            let shown = image_placeholder(number);
            placeholders.push(shown);
        }
        for shown in &placeholders {
            for (at, _) in before.match_indices(shown.as_str()) {
                let from = before[..at].chars().count();
                let to = from + shown.chars().count();
                if start < end && start < to && end > from {
                    start = start.min(from);
                    end = end.max(to);
                } else if start == end && from < start && start < to {
                    start = to;
                    end = to;
                }
            }
        }

        if (start, end) == edited {
            return true;
        }

        let inserted = &new[head..new.len() - tail];
        let kept = old[..start].iter().chain(inserted).chain(&old[end..]);
        let text: String = kept.collect();
        let cursor = start + inserted.len();
        self.rewrite(&text, Some(cursor));

        true
    }

    /// Long text as the placeholder it goes in the draft as, kept to expand on submit
    pub(crate) fn folded(&mut self, text: String) -> String {
        let short = text.chars().count() <= MAX_UNFOLDED_CHARS;
        if short && text.lines().count() <= MAX_UNFOLDED_LINES {
            return text;
        }

        // A ! hidden in the placeholder would still run the paste as a shell command
        let (marker, text) = match shell_command(&text) {
            Some(command) => ("!", command.to_owned()),
            None => ("", text),
        };
        let number = self.pastes.len() + 1;
        let shown = placeholder(number, &text);
        self.pastes.push(text);
        format!("{marker}{shown}")
    }

    /// Keeps `shell`, with the cursor at the end or at `cursor`
    fn rewrite(&mut self, text: &str, cursor: Option<usize>) {
        self.area = input_box(text);
        self.top = 0;
        let Some(cursor) = cursor else {
            return;
        };

        let placed: String = text.chars().take(cursor).collect();
        let row = placed.matches('\n').count();
        let line = placed.rsplit('\n').next().unwrap_or_default();
        let col = line.chars().count();
        let row = u16::try_from(row).unwrap_or(u16::MAX);
        let col = u16::try_from(col).unwrap_or(u16::MAX);
        self.area.move_cursor(CursorMove::Jump(row, col));
    }
}

pub(crate) fn input_box(text: &str) -> TextArea<'static> {
    let lines = text.split('\n').map(str::to_owned).collect();
    let mut input = TextArea::new(lines);
    input.move_cursor(CursorMove::Bottom);
    input.move_cursor(CursorMove::End);

    input.set_wrap_mode(WrapMode::Glyph);
    input.set_placeholder_style(DIM);
    input.set_selection_style(SELECTED);
    input.set_cursor_line_style(Style::new());
    // Input methods place their candidate window at the hardware cursor,
    // so the textarea cursor is not drawn
    input.set_cursor_style(Style::new());

    input
}

/// How a line wraps in the box
struct Wrap {
    rows: usize,
    /// Where its last row starts, in chars
    last: usize,
    /// The columns its last row takes
    used: usize,
}

/// Must agree with the textarea's `WrapMode::Glyph`, which breaks between graphemes
/// and counts each as wide as its chars together
fn wrap(line: &str, width: usize, tab: usize) -> Wrap {
    let cells = |grapheme: &str, col: usize| {
        let mut end = col;
        for c in grapheme.chars() {
            end += match c {
                '\t' => tab - end % tab,
                c => c.width().unwrap_or(0),
            };
        }
        end - col
    };

    let mut wrap = Wrap {
        rows: 1,
        last: 0,
        used: 0,
    };
    let mut chars = 0;
    for grapheme in line.graphemes(true) {
        let mut w = cells(grapheme, wrap.used);
        // A row breaks only after it took a grapheme, even one of no width
        if chars > wrap.last && wrap.used + w > width {
            wrap.rows += 1;
            wrap.last = chars;
            wrap.used = 0;
            w = cells(grapheme, 0);
        }
        wrap.used += w;
        chars += grapheme.chars().count();
    }

    wrap
}

fn placeholder(number: usize, text: &str) -> String {
    let lines = text.lines().count();
    if lines > 1 {
        return format!("[paste #{number}: {lines} lines]");
    }

    let chars = text.chars().count();
    format!("[paste #{number}: {chars} characters]")
}

/// Strips leading whitespace first, as submitting does
fn shell_command(text: &str) -> Option<&str> {
    let command = text.trim_start().strip_prefix('!')?;
    Some(command.trim_start())
}

#[cfg(test)]
mod tests {
    use crate::tui::draft::{input_box, wrap};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::widgets::Widget;
    use ratatui_textarea::CursorMove;

    /// The textarea shows a cursor at the end of a line on its last row, after the columns it takes
    #[test]
    fn wrap_matches_textarea() {
        let lines = [
            "naïve café résumé",
            "🐍🐍🐍🐍🐍",
            "a🐍🐍🐍 café",
            "\tcafé\tnaïve",
            "e\u{301}e\u{301}x\u{200b}",
            "\u{200b}🐍 naïve",
            "",
        ];
        for line in lines {
            for width in 1..=12 {
                let mut input = input_box(line);
                let area = Rect::new(0, 0, width, 30);
                let mut buffer = Buffer::empty(area);
                (&input).render(area, &mut buffer);
                let tab = usize::from(input.tab_length());
                let wrap = wrap(line, usize::from(width), tab);

                let end = input.screen_cursor();
                assert_eq!(
                    (end.row + 1, end.col),
                    (wrap.rows, wrap.used),
                    "{line:?} {width}"
                );

                let last = u16::try_from(wrap.last).expect("column");
                input.move_cursor(CursorMove::Jump(0, last));
                let start = input.screen_cursor();
                assert_eq!(
                    (start.row, start.col),
                    (wrap.rows - 1, 0),
                    "{line:?} {width}"
                );
            }
        }
    }
}
