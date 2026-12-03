use crate::conversation::{Conversation, Entry};
use crate::tui::picture;
use crate::tui::render::{Render, Row};
use ratatui::layout::{Position, Rect};
use std::path::PathBuf;
use std::time::Instant;

const UNSENT_HINT: &str = "Goes to the model with your next message";

#[derive(Clone, Copy)]
pub(crate) struct Rows<'a> {
    blocks: &'a [Block],
    /// Where each block's first row sits, with the total last
    starts: &'a [usize],
}

impl<'a> Rows<'a> {
    pub(crate) fn len(&self) -> usize {
        self.starts.last().copied().unwrap_or(0)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Rows past the end count on from it, like the lines drawn after the transcript
    pub(crate) fn anchor(&self, row: usize) -> Anchor {
        let total = self.len();
        if row >= total {
            let offset = row - total;
            let block = self.blocks.len();
            return Anchor { block, offset };
        }

        // Blocks without rows start where the next one does and are passed over
        let after = self.starts.partition_point(|start| *start <= row);
        let block = after - 1;
        let offset = row - self.starts[block];
        Anchor { block, offset }
    }

    /// An offset past the end of its block stays on the block's last row
    pub(crate) fn row_at(&self, anchor: Anchor) -> usize {
        if anchor.block >= self.blocks.len() {
            return self.len() + anchor.offset;
        }

        let start = self.starts[anchor.block];
        let end = self.starts[anchor.block + 1];
        (start + anchor.offset).min(end.saturating_sub(1))
    }

    pub(crate) fn get(&self, index: usize) -> Option<&'a Row> {
        let anchor = self.anchor(index);
        let block = self.blocks.get(anchor.block)?;
        block.rows.get(anchor.offset)
    }

    pub(crate) fn from(&self, row: usize) -> impl Iterator<Item = &'a Row> {
        let anchor = self.anchor(row);
        let blocks = self.blocks.get(anchor.block..).unwrap_or_default();
        let rows = blocks.iter().flat_map(|block| &block.rows);
        rows.skip(anchor.offset)
    }
}

/// A row named by the block it belongs to and its place there, which laying out again keeps
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Anchor {
    block: usize,
    offset: usize,
}

/// Which rows of the conversation the screen shows, kept from frame to frame
#[derive(Debug, Default)]
pub(crate) struct Viewport {
    /// Rows scrolled back from the bottom
    pub(crate) back: usize,
    /// The most rows the last frame could scroll back
    bottom: usize,
    /// Where the last frame drew the scrollbar, empty without one
    pub(crate) bar: Rect,
}

impl Viewport {
    pub(crate) fn top(&self) -> usize {
        self.bottom.saturating_sub(self.back)
    }

    pub(crate) fn scroll_up(&mut self, rows: usize) {
        self.back = self.back.saturating_add(rows);
    }

    pub(crate) fn scroll_down(&mut self, rows: usize) {
        self.back = self.back.saturating_sub(rows);
    }

    /// Inverts where `place_bar` puts the thumb, so it is drawn on the cell it was dragged to
    pub(crate) fn drag_to(&mut self, row: u16) {
        let last = usize::from(self.bar.height.saturating_sub(1));
        let offset = usize::from(row.saturating_sub(self.bar.top()));
        let top = (offset.min(last) * self.bottom + last / 2).checked_div(last);
        let top = top.unwrap_or(self.bottom);
        self.back = self.bottom - top.min(self.bottom);
    }

    /// Shows `total` rows `height` at a time, from the row `anchored` a view scrolled back stays
    /// on, and returns the first row shown
    pub(crate) fn settle(&mut self, total: usize, height: usize, anchored: Option<usize>) -> usize {
        let bottom = total.saturating_sub(height);
        if let Some(top) = anchored {
            self.back = bottom.saturating_sub(top);
        }

        self.back = self.back.min(bottom);
        self.bottom = bottom;
        self.bar = Rect::default();
        self.top()
    }

    /// Puts the scrollbar in the last column of `track` and returns where its thumb goes,
    /// or None when there is nothing to scroll
    pub(crate) fn place_bar(&mut self, track: Rect) -> Option<Position> {
        // The thumb's row below divides by the rows to scroll and needs a row to move in
        if self.bottom == 0 || track.is_empty() {
            return None;
        }

        let column = track.right().saturating_sub(1);
        self.bar = Rect::new(column, track.top(), 1, track.height);
        let last = usize::from(track.height - 1);
        let offset = (self.top() * last + self.bottom / 2) / self.bottom;
        let row = track.top() + offset.min(last) as u16;
        Some(Position::new(column, row))
    }
}

/// Rows of one entry, the live step or the unsent hint
#[derive(Default)]
struct Block {
    rows: Vec<Row>,
    /// Laid out for the current width and expansion and the pictures loaded since
    fresh: bool,
    pictured: bool,
}

impl Block {
    fn drawn(render: &mut Render) -> Self {
        let (rows, pictured) = render.take();
        Self {
            rows,
            fresh: true,
            pictured,
        }
    }
}

/// Caches settled entries a block each and redraws the rest only after a change,
/// so a new conversation needs a new transcript
#[derive(Default)]
pub(crate) struct Transcript {
    /// One per settled entry, then one per held entry, the live step and the unsent hint
    blocks: Vec<Block>,
    /// How many blocks hold settled entries, which stay cached across frames
    settled: usize,
    /// Where each block's first row sits, with the total last
    starts: Vec<usize>,
    /// The conversation's revision when the blocks after the settled ones were drawn
    drawn: u64,
    /// Width and expansion
    layout: (u16, bool),
    /// How many pictures had loaded at the last layout
    loaded: u64,
    /// The session's directory, where relative paths start
    cwd: PathBuf,
}

impl Transcript {
    pub(crate) fn new(cwd: PathBuf) -> Self {
        Self {
            cwd,
            ..Self::default()
        }
    }

    /// Blocks still out of date, or pictures that loaded since the last layout
    pub(crate) fn outdated(&self) -> bool {
        let settled = &self.blocks[..self.settled];
        let stale = settled.iter().any(|block| !block.fresh);
        stale || picture::loaded() != self.loaded
    }

    pub(crate) fn rows(&self) -> Rows<'_> {
        Rows {
            blocks: &self.blocks,
            starts: &self.starts,
        }
    }

    /// Lays out the `height` rows from `top`, or those at the bottom without it, then other
    /// entries nearest the bottom first until `deadline`, and always at least one
    pub(crate) fn lay_out(
        &mut self,
        talk: &Conversation,
        width: u16,
        expanded: bool,
        top: Option<Anchor>,
        height: usize,
        deadline: Instant,
    ) {
        let loaded = picture::loaded();
        let resized = self.layout != (width, expanded);
        let reloaded = self.loaded != loaded;
        if resized || reloaded {
            // A picture that finished loading changes only the rows of blocks that asked for one
            for block in &mut self.blocks[..self.settled] {
                block.fresh &= !resized && !block.pictured;
            }
        }
        self.layout = (width, expanded);
        self.loaded = loaded;

        let mut render = Render::new(width, expanded);
        render.cwd = self.cwd.clone();
        let entries = talk.entries();
        let changed = self.drawn != talk.revision() || self.settled != entries.len();
        if resized || reloaded || changed {
            self.drawn = talk.revision();
            // Entries held when the rest was drawn may have settled since, and come out of date
            self.blocks.truncate(self.settled);
            self.blocks.resize_with(entries.len(), Block::default);
            self.settled = entries.len();

            for entry in talk.held() {
                render.entry(entry);
                let block = Block::drawn(&mut render);
                self.blocks.push(block);
            }
            if let Some(step) = talk.live() {
                render.step(step);
                let block = Block::drawn(&mut render);
                self.blocks.push(block);
            }
            if talk.shell_unsent() {
                let hint = Entry::Info(UNSENT_HINT.to_owned());
                render.entry(&hint);
                let block = Block::drawn(&mut render);
                self.blocks.push(block);
            }
        }

        match top {
            Some(anchor) => {
                let mut shown = 0;
                for index in anchor.block..self.settled {
                    if shown >= anchor.offset.saturating_add(height) {
                        break;
                    }
                    self.refresh(&mut render, entries, index);
                    shown += self.blocks[index].rows.len();
                }
            }
            None => {
                let held = &self.blocks[self.settled..];
                let mut below: usize = held.iter().map(|block| block.rows.len()).sum();
                for index in (0..self.settled).rev() {
                    if below >= height {
                        break;
                    }
                    self.refresh(&mut render, entries, index);
                    below += self.blocks[index].rows.len();
                }
            }
        }

        let mut refreshed = false;
        for index in (0..self.settled).rev() {
            if refreshed && Instant::now() >= deadline {
                break;
            }
            refreshed |= self.refresh(&mut render, entries, index);
        }

        self.starts.clear();
        let mut total = 0;
        for block in &self.blocks {
            self.starts.push(total);
            total += block.rows.len();
        }
        self.starts.push(total);
    }

    /// Returns whether the block was out of date
    fn refresh(&mut self, render: &mut Render, entries: &[Entry], index: usize) -> bool {
        if self.blocks[index].fresh {
            return false;
        }

        render.entry(&entries[index]);
        self.blocks[index] = Block::drawn(render);
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::conversation::{Conversation, Outcome};
    use crate::tui::picture;
    use crate::tui::render::Row;
    use crate::tui::tests::written;
    use crate::tui::transcript::Transcript;
    use agent_client_protocol_schema::v1::SessionUpdate;
    use serde_json::{json, Value};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    use std::{fs, thread};

    const LAYOUTS: [(u16, bool); 4] = [(50, false), (37, true), (80, true), (50, false)];

    fn update(talk: &mut Conversation, update: Value) {
        let update: SessionUpdate = serde_json::from_value(update).expect("update");
        talk.update(&update);
    }

    fn text(kind: &str, text: &str) -> Value {
        json!({ "sessionUpdate": kind, "content": { "type": "text", "text": text } })
    }

    /// A step that thinks, writes, runs code and ends
    fn step(talk: &mut Conversation, round: usize, picture: Option<&str>) {
        let thought = "Weigh the naïve parser first. Then check the résumé. ".repeat(round + 2);
        let thought = text("agent_thought_chunk", &thought);
        update(talk, thought);
        let mut message = format!("Plan for café {round} 🐍:\n\n- read `data.csv`\n");
        if let Some(picture) = picture {
            message += &format!("\n![chart]({picture})\n");
        }
        let message = text("agent_message_chunk", &message);
        update(talk, message);

        let id = format!("call_{round}");
        let code =
            format!("```python\nfor i in range({round}):\n    print('café', i)  # naïve\n```");
        let code = json!([{ "type": "content", "content": { "type": "text", "text": code } }]);
        let call = json!({
            "sessionUpdate": "tool_call",
            "toolCallId": id,
            "title": "eval",
            "status": "in_progress",
            "content": code,
        });
        update(talk, call);
        let output: String = (0..30)
            .map(|i| format!("line {i}: résumé {round} 🐍\n"))
            .collect();
        let output = json!({ "type": "content", "content": { "type": "text", "text": output } });
        let content = json!([code[0], output]);
        let ran = json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": id,
            "status": "completed",
            "content": content,
        });
        update(talk, ran);

        let ended = json!({
            "sessionUpdate": "usage_update",
            "used": 1000,
            "size": 64000,
            "_meta": { "duration": 1.5 },
        });
        update(talk, ended);
    }

    fn seen<'a>(rows: impl Iterator<Item = &'a Row>) -> Vec<String> {
        rows.map(|row| format!("{row:?}")).collect()
    }

    fn fresh(talk: &Conversation, layout: (u16, bool)) -> Transcript {
        let (width, expanded) = layout;
        let mut fresh = Transcript::new(PathBuf::new());
        let now = Instant::now();
        fresh.lay_out(talk, width, expanded, None, usize::MAX, now);
        fresh
    }

    /// Unlike `outdated`, blind to the pictures that tests on other threads load
    fn stale(transcript: &Transcript) -> bool {
        let settled = &transcript.blocks[..transcript.settled];
        settled.iter().any(|block| !block.fresh)
    }

    /// Lays out a block past the view each frame, which in the end matches laying out at once
    fn check(transcript: &mut Transcript, talk: &Conversation, layout: (u16, bool)) {
        let (width, expanded) = layout;
        for _ in 0..=talk.entries().len() {
            let now = Instant::now();
            transcript.lay_out(talk, width, expanded, None, 3, now);
            if !stale(transcript) {
                break;
            }
        }
        assert!(!stale(transcript));

        let laid = transcript.rows();
        let fresh = fresh(talk, layout);
        assert_eq!(seen(laid.from(0)), seen(fresh.rows().from(0)));
    }

    #[test]
    fn relayout_matches_fresh() {
        let written = written("transcript", 40, 20);
        let picture = written.display().to_string();
        let mut talk = Conversation::default();
        let mut transcript = Transcript::new(PathBuf::new());

        // A picture that loads after its step settled replaces its spinner
        talk.task("Show the café chart");
        step(&mut talk, 0, Some(&picture));
        talk.finish_turn(Outcome::Answered);
        let now = Instant::now();
        transcript.lay_out(&talk, 50, false, None, usize::MAX, now);
        let spinning = seen(transcript.rows().from(0));
        let deadline = Instant::now() + Duration::from_secs(10);
        while picture::loading() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(transcript.outdated());
        check(&mut transcript, &talk, (50, false));
        assert_ne!(seen(transcript.rows().from(0)), spinning);

        for (round, layout) in LAYOUTS.into_iter().enumerate() {
            let task = format!("Fix café_{round}.py 🐍");
            talk.task(&task);
            step(&mut talk, round + 1, Some(&picture));
            check(&mut transcript, &talk, layout);

            let thought = text("agent_thought_chunk", "Then the naïve résumé.");
            update(&mut talk, thought);
            let (width, expanded) = layout;
            check(&mut transcript, &talk, (width + 3, !expanded));

            talk.finish_turn(Outcome::Answered);
            check(&mut transcript, &talk, layout);
        }
        fs::remove_dir_all(written.parent().expect("dir")).ok();
    }

    /// The first frame after a layout change shows the view right and leaves the rest for later
    #[test]
    fn view_laid_first() {
        let mut talk = Conversation::default();
        for round in 0..8 {
            let task = format!("Fix café_{round}.py 🐍");
            talk.task(&task);
            step(&mut talk, round, None);
            talk.finish_turn(Outcome::Answered);
        }
        let mut transcript = fresh(&talk, (50, false));
        let expanded = fresh(&talk, (50, true));
        let expanded = expanded.rows();

        let middle = transcript.rows().len() / 2;
        let anchor = transcript.rows().anchor(middle);
        let now = Instant::now();
        transcript.lay_out(&talk, 50, true, Some(anchor), 10, now);
        assert!(transcript.outdated());
        let rows = transcript.rows();
        let top = rows.row_at(anchor);
        let wanted_top = expanded.row_at(anchor);
        let shown = rows.from(top).take(10);
        let wanted = expanded.from(wanted_top).take(10);
        assert_eq!(seen(shown), seen(wanted));

        let mut transcript = fresh(&talk, (50, false));
        transcript.lay_out(&talk, 50, true, None, 10, now);
        assert!(transcript.outdated());
        let rows = transcript.rows();
        let shown = rows.from(rows.len() - 10);
        let wanted = expanded.from(expanded.len() - 10);
        assert_eq!(seen(shown), seen(wanted));
    }
}
