use crate::agent::{retried, Event, Failure, Turn};
use crate::model::{ChatMessage, Purpose};
use crate::prompt;
use crate::steps::{
    bytes, estimate, text_bytes, MemoryStep, SummaryStep, Usage, MAX_OBSERVATION_CHARS,
};
use crate::utils::truncated;
use crate::worker::Globals;
use crate::{Error, Result};
use std::time::Instant;
use tracing::{info, warn};

/// Reserved for the next reply only, as the summary request has its own budget
const RESERVE_SHARE: f64 = 0.15;
const MAX_RESERVE_TOKENS: u64 = 16_384;
const MAX_RECENT_SHARE: f64 = 0.15;
/// The rest is left for the summary or the review
const MAX_TRANSCRIPT_SHARE: f64 = 0.7;
const MIN_TRANSCRIPT_SHARE: f64 = 0.25;
const MIN_OBSERVATION_CHARS: usize = 1024;

impl Turn<'_> {
    /// An interrupt before the summary is written yields none and is recorded by the next step,
    /// and one while the names are listed keeps the summary without them
    pub(crate) async fn compact(&mut self) -> Result<()> {
        let model = &*self.agent.model;
        let Some(window) = model.context_window() else {
            return Ok(());
        };

        let takes = |kind| model.takes(kind);
        let used = self.memory.tokens(&self.system, &takes, Some(window));
        let reserve = (window as f64 * RESERVE_SHARE) as u64;
        let reserve = reserve.min(MAX_RESERVE_TOKENS);
        // As much as a step may grow the conversation past where the summary request still fits
        let headroom = reserve;
        // Servers may refuse a request whose input and output limit together pass the window,
        // and past half of what the system prompt leaves, every step would compact again
        let output = model.max_tokens();
        let size = text_bytes(&self.system);
        let system = estimate(size);
        let left = window.saturating_sub(system);
        let limit = output.unwrap_or(0).min(left / 2);
        let reserve = reserve.max(limit);
        // The summary request goes on from the conversation with the instruction and leaves its
        // reply the room of a step's, so compaction starts that much earlier, within the same half
        let size = text_bytes(&prompt::summarize(true, ""));
        let asking = estimate(size);
        let early = asking + headroom;
        let early = early.min((left / 2).saturating_sub(reserve));
        let interrupted = self.agent.interrupt.triggered();
        if interrupted || used + early < window - reserve {
            return Ok(());
        }

        let visible = self.memory.visible();

        // What is kept counts against what the system prompt leaves, or it could fill that alone
        let max_recent = (left as f64 * MAX_RECENT_SHARE) as u64;
        let mut recent = 0;
        let mut kept = 0;
        for step in visible.steps.iter().rev() {
            let messages = step.messages(&mut 0, &takes);
            let sent = bytes(&messages);
            recent += estimate(sent);
            if recent > max_recent {
                break;
            }
            kept += 1;
        }
        let unseen = self.unseen(left / 2);
        let kept = kept.max(unseen);

        let fits = used + asking + reserve <= window;
        match self.summarize(kept, "", fits).await {
            Ok(_) | Err(Failure::Interrupted) => Ok(()),
            // The step still runs while the conversation and the output limit fit
            Err(Failure::Model(error)) if used + limit < window => {
                warn!("compact: failed, {error}");
                Ok(())
            }
            Err(Failure::Model(error)) => Err(error.into()),
        }
    }

    /// Summarizes every step the model has seen, as the user asked with `instructions`, and gives
    /// false when interrupted
    pub(crate) async fn compact_asked(&mut self, instructions: &str) -> Result<bool> {
        if self.agent.interrupt.triggered() {
            return Ok(false);
        }

        let window = self.agent.model.context_window();
        let size = text_bytes(&self.system);
        let system = estimate(size);
        let left = window.map_or(u64::MAX, |window| window.saturating_sub(system));
        let kept = self.unseen(left / 2);

        // Compaction keeps the conversation short of where the summary request no longer fits,
        // and one a server refuses still falls back to the transcript
        match self.summarize(kept, instructions, true).await {
            Ok(true) => Ok(true),
            Ok(false) => {
                let message = "compact: nothing to summarize yet".to_owned();
                Err(Error::InvalidParams(message))
            }
            Err(Failure::Interrupted) => Ok(false),
            Err(Failure::Model(error)) => Err(error.into()),
        }
    }

    /// How many of the latest steps the model hasn't seen, which stay unsummarized unless together
    /// they pass `max` tokens
    fn unseen(&self, max: u64) -> usize {
        let model = &*self.agent.model;
        let takes = |kind| model.takes(kind);
        let visible = self.memory.visible();
        let mut size = 0;
        let mut count = 0;
        for step in visible.steps.iter().rev() {
            // The model hasn't seen what came of a reply's calls or error, nor any other step
            let reported = match step {
                MemoryStep::Action(action) if action.calls.is_empty() && action.error.is_none() => {
                    break;
                }
                MemoryStep::Action(_) => true,
                // Visible steps hold no summaries
                _ => false,
            };

            let messages = step.messages(&mut 0, &takes);
            let sent = bytes(&messages);
            size += estimate(sent);
            if size > max {
                break;
            }
            count += 1;
            // The model has seen everything before this step
            if reported {
                break;
            }
        }
        count
    }

    /// Summarizes the visible steps but the last `kept`, as the user's `instructions` ask, in the
    /// next step's request with the instruction after it when that `fits`, giving false when none
    /// is older and leaving a failure, which may end the turn, for the caller to log
    async fn summarize(
        &mut self,
        kept: usize,
        instructions: &str,
        fits: bool,
    ) -> Result<bool, Failure> {
        let model = &*self.agent.model;
        let window = model.context_window();
        let takes = |kind| model.takes(kind);
        let visible = self.memory.visible();
        let older = &visible.steps[..visible.steps.len() - kept];
        if older.is_empty() {
            return Ok(false);
        }
        // A restart among the kept steps would read as undoing the names listed before them
        let restarted = visible.steps[older.len()..]
            .iter()
            .any(|step| matches!(step, MemoryStep::Restarted));

        self.sink.event(Event::Compact);
        let interrupt = &self.agent.interrupt;
        let started = Instant::now();
        let mut previous = visible.summary.map(|summary| summary.summary.clone());
        let mut usage = Usage::default();
        let mut start = 0;

        // As the next step's request with the instruction after it, which the prompt cache serves
        if fits {
            let mut request = self.memory.conversation(&self.system, &takes, window);
            let asked = prompt::summarize(kept > 0, instructions);
            request.push(ChatMessage::user(asked));
            let replying = retried(model, interrupt, &request, Purpose::Step, &mut *self.sink);
            let (replied, measured) = replying.await;
            match replied {
                Ok(text) => {
                    usage.add(&measured);
                    previous = Some(text.trim().to_owned());
                    start = older.len();
                }
                Err(Failure::Model(error)) => {
                    info!("compact: falling back to the transcript, {error}")
                }
                Err(interrupted) => {
                    info!("compact: interrupted");
                    self.sink.event(Event::CompactEnd(Err(&interrupted)));
                    return Err(interrupted);
                }
            }
        }

        // Else the transcript goes in requests of their own, which chunk it oldest first with the
        // summary so far when it does not fit and cut only a step too big alone
        let output = model.max_tokens();
        let summarizer = prompt::summarizer();
        while start < older.len() {
            // The request also holds the prompt and the summary so far
            let asked = prompt::summary("", previous.as_deref(), true, instructions);
            let fixed = text_bytes(&summarizer) + text_bytes(&asked);
            let fixed = estimate(fixed);
            let budget = match window {
                Some(window) => transcript_budget(window, output, fixed),
                None => u64::MAX,
            };

            // Steps up to `end` fit and steps up to `over` do not
            let mut end = start + 1;
            let mut transcript = squeezed(&[older[start..end].to_vec()], budget).remove(0);
            let mut over = older.len() + 1;
            while over - end > 1 {
                let middle = (end + over) / 2;
                let longer = prompt::transcript(&older[start..middle], usize::MAX);
                let size = text_bytes(&longer);
                if estimate(size) <= budget {
                    end = middle;
                    transcript = longer;
                } else {
                    over = middle;
                }
            }
            start = end;

            let trailing = kept > 0 && end == older.len();
            let asked = prompt::summary(&transcript, previous.as_deref(), trailing, instructions);
            let request = [
                ChatMessage::System(summarizer.clone()),
                ChatMessage::user(asked),
            ];

            let replying = retried(
                model,
                interrupt,
                &request,
                Purpose::Summary,
                &mut *self.sink,
            );
            let (replied, measured) = replying.await;
            let text = match replied {
                // A cut-off summary is kept too
                Ok(text) => text,
                Err(failure) => {
                    if failure == Failure::Interrupted {
                        info!("compact: interrupted");
                    }
                    self.sink.event(Event::CompactEnd(Err(&failure)));
                    return Err(failure);
                }
            };
            usage.add(&measured);
            previous = Some(text.trim().to_owned());
        }

        // Summarized steps never go back, so they keep no items of their provider
        let mut recent = kept;
        for step in self.memory.steps.iter_mut().rev() {
            match step {
                MemoryStep::Summary(_) => {}
                _ if recent > 0 => recent -= 1,
                MemoryStep::Action(action) => action.sealed = None,
                _ => {}
            }
        }

        let summary = previous.expect("summary");
        // Covers every chunk and the time spent waiting to retry
        usage.duration = started.elapsed().as_secs_f64();
        let globals = match restarted {
            true => Globals::default(),
            false => self.worker.globals().await,
        };
        let summary = SummaryStep {
            summary,
            globals,
            kept,
            usage,
            used: None,
        };

        self.memory.steps.push(MemoryStep::Summary(summary));
        let used = self.memory.tokens(&self.system, &takes, window);
        let Some(MemoryStep::Summary(summary)) = self.memory.steps.last_mut() else {
            panic!("summary");
        };
        summary.used = Some(used);
        let seconds = summary.usage.duration;
        info!("compact: done [kept={kept}, elapsed={seconds:.1}s]");
        self.sink.event(Event::CompactEnd(Ok(summary)));
        self.sink.saved(self.memory);

        Ok(true)
    }
}

/// What the transcript of a request takes of the window, when the request also holds the output
/// limit and `fixed` tokens, as a smaller budget would make every step a chunk of its own
pub(crate) fn transcript_budget(window: u64, output: Option<u64>, fixed: u64) -> u64 {
    let share = (window as f64 * MAX_TRANSCRIPT_SHARE) as u64;
    let Some(output) = output else {
        return share;
    };

    let room = window.saturating_sub(output + fixed);
    let least = (window as f64 * MIN_TRANSCRIPT_SHARE) as u64;
    share.min(room).max(least)
}

/// Always returns transcripts of `parts` however long, cutting the observations of all of them
/// first and then the middle of them joined into one
pub(crate) fn squeezed(parts: &[Vec<&MemoryStep>], budget: u64) -> Vec<String> {
    // Stored observations are already cut and a second cut would lose their count,
    // so try them as they are
    let mut max = usize::MAX;
    let (texts, tokens) = loop {
        let mut texts = Vec::new();
        let mut size = 0;
        for steps in parts {
            let text = prompt::transcript(steps, max);
            size += text_bytes(&text);
            texts.push(text);
        }
        let tokens = estimate(size);
        if tokens <= budget {
            return texts;
        }
        if max <= MIN_OBSERVATION_CHARS {
            break (texts, tokens);
        }
        max = max.min(MAX_OBSERVATION_CHARS) / 2;
    };

    // Tokens become characters at the text's average rate,
    // so a denser head or tail may pass the budget a little
    let text = texts.join("\n\n");
    let chars = text.chars().count() as u64;
    let kept = budget.saturating_mul(chars) / tokens;
    let cut = truncated(&text, kept as usize);
    vec![cut]
}

#[cfg(test)]
mod tests {
    use crate::agent::compact::*;
    use crate::agent::tests::{called, recorded, reply, Run, Script};
    use crate::model::{Generating, MediaKind, Model, ModelError, StreamDelta, TokenUsage};
    use crate::steps::tests::{asked, coded, metered, replied};
    use crate::steps::{AgentMemory, AgentStep, Exit, ShellStep};
    use crate::tests::content;
    use crate::worker::Variable;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    fn agent(window: Option<u64>, replies: Vec<Result<Script, ModelError>>) -> Run {
        recorded(replies, window, Box::new(|_| {}))
    }

    /// A window that leaves 1000 tokens past the system prompt of these agents,
    /// and the measured input from which a step compacts first
    fn sized() -> (u64, u64) {
        let mut run = agent(None, vec![Ok(reply("Done"))]);
        let mut memory = AgentMemory::default();
        run.agent.turn(&mut memory, "Go").expect("run");
        let requests = run.requests.lock().expect("requests");
        let system = content(&requests[0][0]);
        let size = text_bytes(&system);
        let window = estimate(size) + 1000;
        let reserve = (window as f64 * RESERVE_SHARE) as u64;
        // Compaction starts earlier by what the summary request needs, within half of the 1000
        let size = text_bytes(&prompt::summarize(true, ""));
        let early = estimate(size) + reserve;
        let early = early.min(500_u64.saturating_sub(reserve));
        (window, window - reserve - early)
    }

    /// Answers as `inner` does, with an output limit
    struct Limited {
        inner: Arc<dyn Model>,
        max_tokens: u64,
    }

    impl Model for Limited {
        fn generate<'a>(
            &'a self,
            conversation: &'a [ChatMessage],
            purpose: Purpose,
            on_delta: &'a mut (dyn FnMut(StreamDelta) + Send),
        ) -> Generating<'a> {
            self.inner.generate(conversation, purpose, on_delta)
        }

        fn context_window(&self) -> Option<u64> {
            self.inner.context_window()
        }

        fn max_tokens(&self) -> Option<u64> {
            Some(self.max_tokens)
        }

        fn takes(&self, kind: MediaKind) -> bool {
            self.inner.takes(kind)
        }
    }

    fn limited(run: &mut Run, max_tokens: u64) {
        let inner = Arc::clone(&run.agent.agent.model);
        run.agent.agent.model = Arc::new(Limited { inner, max_tokens });
    }

    fn watched(
        window: Option<u64>,
        replies: Vec<Result<Script, ModelError>>,
    ) -> (Run, Arc<Mutex<Vec<String>>>) {
        let events = Arc::<Mutex<Vec<String>>>::default();
        let seen = Arc::clone(&events);
        let on_event = Box::new(move |event: Event| {
            let kind = match event {
                Event::Compact => "compact".to_owned(),
                Event::CompactEnd(Ok(summary)) => format!("summary: {}", summary.summary),
                Event::CompactEnd(Err(error)) => format!("failed: {error}"),
                _ => return,
            };
            seen.lock().expect("events").push(kind);
        });

        let run = recorded(replies, window, on_event);
        (run, events)
    }

    fn measured(script: Script, input_tokens: u64) -> Result<Script, ModelError> {
        Ok(Script {
            usage: Some(TokenUsage::new(input_tokens, 10)),
            ..script
        })
    }

    /// With the window of `sized`, which compacts from `start` on,
    /// this compacts before the third step and keeps only the second
    fn filling(start: u64) -> Vec<Result<Script, ModelError>> {
        vec![
            measured(called("x = 41\nprint('a' * 600)"), start - 400),
            measured(called("print('data')"), start + 10),
            measured(reply("x holds 41."), 900),
            measured(reply("42"), start - 400),
        ]
    }

    fn contents(request: &[ChatMessage]) -> Vec<String> {
        request.iter().map(content).collect()
    }

    #[test]
    fn older_steps_summarized() {
        let (window, start) = sized();
        let mut replies = filling(start);
        for script in replies.iter_mut().flatten() {
            let item =
                json!({ "type": "reasoning", "id": "rs_1", "encrypted_content": "gAAAA-café" });
            script.sealed = vec![item];
        }
        let (mut run, events) = watched(Some(window), replies);
        let mut memory = AgentMemory::default();
        let answer = run.agent.turn(&mut memory, "Add 1 to x").expect("run");
        assert_eq!(answer, Some("42".to_owned()));

        let requests = run.requests.lock().expect("requests");
        let [system, asked] = &requests[2][..] else {
            panic!("{:?}", requests[2]);
        };
        assert_eq!(content(system), prompt::summarizer());

        // The summarizer reads the older steps, and the latest stays word for word after the summary
        let asked = content(asked);
        assert!(
            asked.contains("Add 1 to x") && asked.contains("x = 41"),
            "{asked}"
        );
        assert!(!asked.contains("print('data')"), "{asked}");

        // The names the code left in the worker follow the summary
        let MemoryStep::Summary(summary) = &memory.steps[3] else {
            panic!("{:?}", memory.steps);
        };
        let x = Variable {
            name: "x".to_owned(),
            kind: "int".to_owned(),
            length: None,
        };
        let held = Globals {
            values: vec![x],
            ..Globals::default()
        };
        assert_eq!(summary.globals, held);
        let after = contents(&requests[3]);
        let summarized = prompt::summarized(summary, None, &["Add 1 to x"]);
        assert_eq!(
            after[1..],
            [summarized.as_str(), "eval:\nprint('data')", "data"]
        );

        let mut kinds = Vec::new();
        let mut sealed = Vec::new();
        for step in &memory.steps {
            let kind = match step {
                MemoryStep::Task(_) => "task",
                MemoryStep::Update(_) => "update",
                MemoryStep::Action(action) => {
                    sealed.push(action.sealed.is_some());
                    "action"
                }
                MemoryStep::Summary(_) => "summary",
                MemoryStep::Shell(_) => "shell",
                MemoryStep::Restarted => "restarted",
                MemoryStep::Done(_) => "done",
                MemoryStep::Review(_) => "review",
                MemoryStep::Dropped => "dropped",
            };
            kinds.push(kind);
        }
        assert_eq!(kinds, ["task", "action", "action", "summary", "action"]);
        assert_eq!(sealed, [false, true, true]);

        let events = events.lock().expect("events");
        assert_eq!(*events, ["compact", "summary: x holds 41."]);
        assert!(summary.used.is_some());

        let saved = serde_json::to_string(&memory).expect("serialize");
        let loaded: AgentMemory = serde_json::from_str(&saved).expect("deserialize");
        let all = |_| true;
        assert_eq!(
            loaded.conversation("", &all, None),
            memory.conversation("", &all, None)
        );
    }

    /// `recall()` reaches the steps a summary took in and not those still in the conversation
    #[test]
    fn replaced_steps_recalled() {
        let (window, start) = sized();
        let mut replies = filling(start);
        let recalling = called("recall('41|data|Add', context=0)");
        replies.insert(3, measured(recalling, start - 400));
        let mut run = agent(Some(window), replies);
        let mut memory = AgentMemory::default();
        let answer = run.agent.turn(&mut memory, "Add 1 to x").expect("run");
        assert_eq!(answer, Some("42".to_owned()));

        let MemoryStep::Action(step) = &memory.steps[4] else {
            panic!("{:?}", memory.steps);
        };
        let recalled = step.calls[0].output();
        assert_eq!(recalled, Some("[Task]\nAdd 1 to x\n\n[Code]\nx = 41"));
    }

    /// Every summary request leaves the output limit free in the window,
    /// also a later chunk that carries the long summary of those before it
    #[test]
    fn summary_fits_output() {
        let window = 16_000;
        let max_tokens = 4000;
        let long = reply(&"brief ".repeat(750));
        let mut run = agent(
            Some(window),
            vec![Ok(long.clone()), Ok(long.clone()), Ok(long)],
        );
        limited(&mut run, max_tokens);
        let earlier = SummaryStep {
            summary: "brief ".repeat(10),
            kept: 1,
            ..SummaryStep::default()
        };
        let mut steps = vec![
            MemoryStep::Task(asked("Print the parts")),
            MemoryStep::Summary(earlier),
        ];
        // Each part is about a thousand tokens and fits a chunk whole
        for _ in 0..30 {
            let printed = "naïve café ".repeat(250);
            let ran = coded("print(part)", Some(printed));
            steps.push(MemoryStep::Action(Box::new(ran)));
        }
        let answered = AgentStep {
            usage: metered(13_000, 10),
            ..replied("Printed them")
        };
        steps.push(MemoryStep::Action(Box::new(answered)));
        let mut memory = AgentMemory { steps };
        run.agent.compact(&mut memory).expect("compact");

        assert!(matches!(memory.steps.last(), Some(MemoryStep::Summary(_))));
        let requests = run.requests.lock().expect("requests");
        assert!(requests.len() > 1, "{}", requests.len());
        for request in requests.iter() {
            let sent: usize = request
                .iter()
                .map(|message| text_bytes(&content(message)))
                .sum();
            assert!(estimate(sent) + max_tokens <= window, "{sent}");
        }
    }

    /// With room for it the summary request is the next step's with the instruction after it,
    /// and one whose reply calls code falls back to the transcript in a request of its own
    #[test]
    fn summary_forked() {
        let window = 20_000;
        let printed = "naïve café ".repeat(1200);
        let answered = AgentStep {
            usage: metered(14_000, 10),
            ..replied("Counted 12 cafés")
        };
        let steps = vec![
            MemoryStep::Task(asked("Count the cafés")),
            MemoryStep::Action(Box::new(coded("print(cafés)", Some(printed)))),
            MemoryStep::Action(Box::new(answered)),
        ];
        let all = |_| true;
        let fell = vec![Ok(called("print(len(cafés))")), Ok(reply("Counted 12."))];
        for (replies, forked) in [(vec![Ok(reply("Counted 12."))], true), (fell, false)] {
            let mut run = agent(Some(window), replies);
            let mut memory = AgentMemory {
                steps: steps.clone(),
            };
            let conversation = memory.conversation("", &all, Some(window));
            run.agent.compact(&mut memory).expect("compact");

            let Some(MemoryStep::Summary(summary)) = memory.steps.last() else {
                panic!("{:?}", memory.steps);
            };
            assert_eq!(summary.summary, "Counted 12.");
            assert_eq!(summary.kept, 1);
            let requests = run.requests.lock().expect("requests");
            let first = &requests[0];
            assert_eq!(first[..conversation.len()], conversation[..]);
            let asked = content(&first[conversation.len()]);
            assert_eq!(asked, prompt::summarize(true, ""));
            assert_eq!(first.len(), conversation.len() + 1);
            let fresh = requests.get(1).map(|request| content(&request[0]));
            let expected = (!forked).then(prompt::summarizer);
            assert_eq!(fresh, expected);
        }
    }

    /// A summary that fails while the conversation still fits leaves the step to run
    #[test]
    fn failed_summary_tolerated() {
        let (window, start) = sized();
        let mut replies = filling(start);
        replies[2] = Err(ModelError::new("the café is closed"));
        let (mut run, events) = watched(Some(window), replies);
        let mut memory = AgentMemory::default();
        let answer = run.agent.turn(&mut memory, "Add 1 to x").expect("run");

        assert_eq!(answer, Some("42".to_owned()));
        let summarized = |step: &MemoryStep| matches!(step, MemoryStep::Summary(_));
        assert!(!memory.steps.iter().any(summarized), "{:?}", memory.steps);
        let events = events.lock().expect("events");
        assert_eq!(events.len(), 2, "{events:?}");
    }

    #[test]
    fn new_task_kept() {
        let (window, start) = sized();
        let replies = vec![
            measured(called("x = 41\nprint('a' * 600)"), start - 400),
            measured(reply("x is 41."), start + 10),
            measured(reply("x holds 41."), 900),
            measured(reply("42"), start - 400),
        ];
        let mut run = agent(Some(window), replies);
        let mut memory = AgentMemory::default();
        run.agent.turn(&mut memory, "Check x").expect("run");
        let answer = run.agent.turn(&mut memory, "Add 1 to x").expect("run");
        assert_eq!(answer, Some("42".to_owned()));

        let requests = run.requests.lock().expect("requests");
        let asked = content(&requests[2][1]);
        assert!(asked.contains("Check x"), "{asked}");
        assert!(!asked.contains("Add 1 to x"), "{asked}");

        let MemoryStep::Summary(summary) = &memory.steps[4] else {
            panic!("{:?}", memory.steps);
        };
        let summarized = prompt::summarized(summary, None, &[]);
        let after = contents(&requests[3]);
        assert_eq!(after[1..], [summarized.as_str(), "x is 41.", "Add 1 to x"]);
    }

    /// A summary the user asks for takes in all the model has seen, also without a window, with
    /// their instructions in the request, and is refused when nothing is older
    #[test]
    fn asked_keeps_unseen() {
        let mut run = agent(None, vec![Ok(reply("Counted 2 cafés."))]);
        let mut empty = AgentMemory::default();
        let refused = run.agent.compacted(&mut empty, "");
        assert!(
            matches!(refused, Err(Error::InvalidParams(_))),
            "{refused:?}"
        );

        let ran = ShellStep {
            command: "ls".to_owned(),
            shell: "sh".to_owned(),
            output: "café.txt".to_owned(),
            end: Exit::Exited(0),
        };
        let steps = vec![
            MemoryStep::Task(asked("Count the cafés")),
            MemoryStep::Action(Box::new(coded("print(cafés)", Some("2".to_owned())))),
            MemoryStep::Action(Box::new(replied("2 cafés"))),
            MemoryStep::Shell(ran),
        ];
        let mut memory = AgentMemory { steps };
        let all = |_| true;
        let conversation = memory.conversation("", &all, None);
        let instructions = "Keep the café prices";
        let compacted = run.agent.compacted(&mut memory, instructions);
        assert!(matches!(compacted, Ok(true)), "{compacted:?}");

        let Some(MemoryStep::Summary(summary)) = memory.steps.last() else {
            panic!("{:?}", memory.steps);
        };
        assert_eq!(summary.kept, 1);
        let requests = run.requests.lock().expect("requests");
        let [request] = &requests[..] else {
            panic!("{requests:?}");
        };
        assert_eq!(request[1..conversation.len()], conversation[1..]);
        let sent = content(&request[conversation.len()]);
        assert_eq!(sent, prompt::summarize(true, instructions));
    }
}
