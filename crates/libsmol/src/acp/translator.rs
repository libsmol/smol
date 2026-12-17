use crate::acp::rpc::{Notice, SessionPeer};
use crate::agent::{Event, Failure};
use crate::prompt::{self, SKIPPED, TOOL};
use crate::steps::{
    estimate, text_bytes, AgentMemory, AgentStep, Call, CallError, DoneStep, Exit, MemoryStep,
    ReviewStep, ShellStep, StepError, SummaryStep, TaskStep, Usage,
};
use agent_client_protocol_schema::v1::{
    ContentBlock, ContentChunk, MessageId, Meta, ResourceLink, SessionUpdate, ToolCall,
    ToolCallContent, ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields, ToolKind, UsageUpdate,
};
use reaper::wire::{
    Goal, GoalState, Measured, Program, Verdict, BACKGROUND, ERROR, GOAL, SHELL, UPDATE, VERDICT,
};
use reqwest::Url;
use serde_json::{json, Value};
use std::mem;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const ESTIMATE_EVERY: Duration = Duration::from_secs(1);
const COMPACTING: &str = "Compact context";
const REVIEWING: &str = "Review the goal";
const RESTARTED: &str = "python: restarted, earlier variables are gone";

pub(crate) struct Translator {
    peer: SessionPeer,
    ids: usize,
    tasks: usize,
    window: u64,
    used: u64,
    calls: Vec<Opened>,
    /// The open compaction or review call
    thinking: Option<String>,
    /// The programs the client last heard are running
    programs: Vec<Program>,
    /// The goal as the client last heard of it
    goal: Option<Goal>,
    progress: Progress,
    copies: PathBuf,
}

struct Opened {
    index: usize,
    id: String,
    ended: bool,
}

#[derive(Default)]
struct Progress {
    /// Counted with `text_bytes`
    bytes: usize,
    /// When generation started or the last estimate was reported
    since: Option<Instant>,
    /// The last reported output estimate, or 0 if none was reported
    reported: u64,
}

impl Translator {
    pub(crate) fn new(peer: SessionPeer, window: Option<u64>, copies: PathBuf) -> Self {
        Self {
            peer,
            ids: 0,
            tasks: 0,
            window: window.unwrap_or(0),
            used: 0,
            calls: Vec::new(),
            thinking: None,
            programs: Vec::new(),
            goal: None,
            progress: Progress::default(),
            copies,
        }
    }

    pub(crate) fn replay(&mut self, memory: &AgentMemory) {
        for step in &memory.steps {
            match step {
                MemoryStep::Task(task) => self.task(task, false),
                MemoryStep::Update(update) => self.task(update, true),
                // Each call's code goes out in one piece
                MemoryStep::Action(step) => {
                    let reasoning = step.reasoning.as_deref().unwrap_or_default();
                    if !reasoning.is_empty() {
                        let chunk = chunk(reasoning);
                        self.peer.update(SessionUpdate::AgentThoughtChunk(chunk));
                    }

                    // Split the text where each call started to restore the live order
                    let mut said = 0;
                    for (index, call) in step.calls.iter().enumerate() {
                        let at = call.at.min(step.text.len()).max(said);
                        let before = step.text.get(said..at).unwrap_or_default();
                        self.said(before);
                        said = at;

                        // Live calls open when their first code chunk arrives,
                        // and unreadable ones open when received
                        if !call.code.is_empty() {
                            self.code(index, &call.code);
                        } else if call.arguments.is_some() {
                            self.unread(index, call);
                        }

                        if call.result.is_some() || call.error.is_some() {
                            self.ran(index, call);
                        }
                    }
                    let rest = step.text.get(said..).unwrap_or_default();
                    self.said(rest);
                    self.step_end(step);
                }
                MemoryStep::Summary(summary) => {
                    self.think(COMPACTING);
                    self.compact_end(Ok(summary));
                }
                MemoryStep::Shell(shell) => {
                    let id = self.shell(&shell.command);
                    self.shell_end(id, shell);
                }
                MemoryStep::Restarted => self.notice(RESTARTED, None),
                MemoryStep::Done(done) => self.ended(done),
                MemoryStep::Review(review) => {
                    self.think(REVIEWING);
                    self.review_end(Ok(review));
                }
                // Only the goal's state shows it
                MemoryStep::Dropped => {}
            }
        }
    }

    pub(crate) fn translate(&mut self, event: Event) {
        match event {
            Event::Thought(text) => {
                self.streamed(text);
                let chunk = chunk(text);
                self.peer.update(SessionUpdate::AgentThoughtChunk(chunk));
            }
            Event::Text(text) => {
                self.streamed(text);
                self.said(text);
            }
            Event::Code(index, code) => {
                self.streamed(code.added);
                self.code(index, code.whole);
            }
            Event::Unread(index, call) => self.unread(index, call),
            Event::Run(index) => {
                if let Some(opened) = self.opened(index) {
                    let fields = ToolCallUpdateFields::new().status(ToolCallStatus::InProgress);
                    let update = ToolCallUpdate::new(opened.id.clone(), fields);
                    self.peer.update(SessionUpdate::ToolCallUpdate(update));
                }
            }
            Event::Output(index, call, output) => {
                if let Some(opened) = self.opened(index) {
                    let code = fenced(&call.code);
                    let output = ToolCallContent::from(output);
                    let content = vec![code, output];
                    let fields = ToolCallUpdateFields::new().content(content);
                    let update = ToolCallUpdate::new(opened.id.clone(), fields);
                    self.peer.update(SessionUpdate::ToolCallUpdate(update));
                }
            }
            Event::RunEnd(index, call) => self.ran(index, call),
            Event::Restarted => self.notice(RESTARTED, None),
            Event::Retry { reason, wait } => {
                for opened in mem::take(&mut self.calls) {
                    let fields = ToolCallUpdateFields::new().status(ToolCallStatus::Failed);
                    let update = ToolCallUpdate::new(opened.id, fields);
                    self.peer.update(SessionUpdate::ToolCallUpdate(update));
                }
                self.notice(reason, Some(wait));
                self.withdraw();
            }
            Event::StepEnd(step) => self.step_end(step),
            // The model error is reported once, by a notice or by the turn's error
            Event::StepFailed(step) => {
                self.close_unrun(step, None);
                self.withdraw();
            }
            Event::Compact => self.think(COMPACTING),
            Event::CompactEnd(result) => self.compact_end(result),
            Event::Review => self.think(REVIEWING),
            Event::ReviewEnd(result) => self.review_end(result),
            Event::Ended(done) => self.ended(done),
            Event::Programs(running) => self.programs(running),
        }
    }

    /// Tells the client only of a change
    pub(crate) fn programs(&mut self, running: &[Program]) {
        if self.programs != running {
            self.programs = running.to_vec();
            self.peer.programs(running);
        }
    }

    /// Tells the client only of a change
    pub(crate) fn goal(&mut self, memory: &AgentMemory) {
        let goal = match memory.goal() {
            Some(goal) => {
                // The last review stands until a turn starts, and a blocked one until the user
                // writes, also past a command they ran
                let mut ruled = None;
                let mut started = false;
                for step in memory.steps.iter().rev() {
                    match step {
                        MemoryStep::Review(review) => {
                            ruled = Some(review);
                            break;
                        }
                        MemoryStep::Task(_) | MemoryStep::Update(_) => break,
                        _ => started |= step.starts_turn(),
                    }
                }

                let state = match (ruled, started) {
                    (Some(review), _) if review.verdict == Verdict::Blocked => {
                        let reason = review.reason.clone();
                        Some(GoalState::Blocked { reason })
                    }
                    (Some(review), false) if review.verdict == Verdict::Waiting => {
                        Some(GoalState::Waiting)
                    }
                    (Some(review), false) if review.verdict == Verdict::Met => Some(GoalState::Met),
                    // A met goal leaves once a turn starts
                    _ if !goal.open() => None,
                    _ => Some(GoalState::Open),
                };
                let condition = goal.task.text.clone();
                state.map(|state| Goal { condition, state })
            }
            None => None,
        };

        if self.goal != goal {
            self.peer.goal(goal.clone());
            self.goal = goal;
        }
    }

    /// Without metrics the client doesn't count it as a step
    pub(crate) fn model_changed(&mut self, window: Option<u64>) {
        self.window = window.unwrap_or(0);
        self.used = 0;
        let update = UsageUpdate::new(0, self.window);
        self.peer.update(SessionUpdate::UsageUpdate(update));
    }

    /// Returns the id of the call that shows the command
    pub(crate) fn shell(&mut self, command: &str) -> String {
        let id = self.next_id();
        let marked = (SHELL.to_owned(), json!(true));
        let meta = Meta::from_iter([marked]);
        let started = ToolCall::new(id.clone(), command)
            .kind(ToolKind::Execute)
            .status(ToolCallStatus::InProgress)
            .meta(meta);
        self.peer.update(SessionUpdate::ToolCall(started));
        id
    }

    /// `output` is all the clipped output so far
    pub(crate) fn shell_output(&self, id: &str, output: &str) {
        let content = vec![ToolCallContent::from(output)];
        let fields = ToolCallUpdateFields::new().content(content);
        let update = ToolCallUpdate::new(id.to_owned(), fields);
        self.peer.update(SessionUpdate::ToolCallUpdate(update));
    }

    pub(crate) fn shell_end(&self, id: String, shell: &ShellStep) {
        let failed = !matches!(shell.end, Exit::Exited(0));
        let status = match failed {
            true => ToolCallStatus::Failed,
            false => ToolCallStatus::Completed,
        };
        let mut content = Vec::new();
        if !shell.output.is_empty() {
            let output = ToolCallContent::from(&shell.output);
            content.push(output);
        }

        let fields = ToolCallUpdateFields::new().status(status).content(content);
        let mut update = ToolCallUpdate::new(id, fields);
        if failed {
            // The client recognizes interrupts as it does on usage updates
            let measured = Measured {
                interrupted: shell.end == Exit::Interrupted,
                ..Measured::default()
            };
            let mut meta = meta_of(&measured);
            meta.insert(ERROR.to_owned(), json!(shell.end.to_string()));
            update = update.meta(meta);
        }
        self.peer.update(SessionUpdate::ToolCallUpdate(update));
    }

    /// Shows a client that declared `BACKGROUND` the programs that ended, as an update of the
    /// running turn unless no turn ran
    pub(crate) fn ended(&mut self, done: &DoneStep) {
        if !self.peer.declared().background {
            return;
        }

        self.tasks += 1;
        let id = format!("task_{}", self.tasks);
        let id = MessageId::new(id);
        let lines: Vec<String> = done.programs.iter().map(prompt::program).collect();
        let text = lines.join("\n");
        let flag = (BACKGROUND.to_owned(), json!(true));
        let mut meta = Meta::from_iter([flag]);
        if !done.idle {
            meta.insert(UPDATE.to_owned(), json!(true));
        }
        let chunk = chunk(&text).message_id(id).meta(meta);
        self.peer.update(SessionUpdate::UserMessageChunk(chunk));
    }

    fn task(&mut self, asked: &TaskStep, appended: bool) {
        self.tasks += 1;
        let id = format!("task_{}", self.tasks);
        let id = MessageId::new(id);
        let mut chunk = chunk(&asked.text).message_id(id);
        let mut meta = Meta::new();
        if appended {
            meta.insert(UPDATE.to_owned(), json!(true));
        }
        if asked.goal {
            meta.insert(GOAL.to_owned(), json!(true));
        }
        if !meta.is_empty() {
            chunk = chunk.meta(meta);
        }
        self.peer.update(SessionUpdate::UserMessageChunk(chunk));
    }

    fn said(&self, text: &str) {
        if !text.is_empty() {
            let chunk = chunk(text);
            self.peer.update(SessionUpdate::AgentMessageChunk(chunk));
        }
    }

    fn streamed(&mut self, text: &str) {
        let progress = &mut self.progress;
        progress.bytes += text_bytes(text);
        let now = Instant::now();
        let since = *progress.since.get_or_insert(now);
        let output = estimate(progress.bytes);

        let due = now.duration_since(since) >= ESTIMATE_EVERY;
        if due && output != progress.reported {
            progress.since = Some(now);
            progress.reported = output;
            // 0 means not measured yet, which the client doesn't treat as context
            let used = match self.used {
                0 => 0,
                used => used + output,
            };
            let measured = Measured {
                estimated_output: Some(output),
                ..Measured::default()
            };
            let meta = meta_of(&measured);
            let update = UsageUpdate::new(used, self.window).meta(meta);
            self.peer.update(SessionUpdate::UsageUpdate(update));
        }
    }

    /// `written` is all of the code so far, and the title carries it too,
    /// since clients such as Zed show it as the command that runs
    fn code(&mut self, index: usize, written: &str) {
        let title = written.trim_matches('\n');
        let code = fenced(written);
        let content = vec![code];
        let update = match self.opened(index) {
            Some(opened) => {
                let fields = ToolCallUpdateFields::new().title(title).content(content);
                let update = ToolCallUpdate::new(opened.id.clone(), fields);
                SessionUpdate::ToolCallUpdate(update)
            }
            None => {
                let id = self.next_id();
                let started = ToolCall::new(id.clone(), title)
                    .kind(ToolKind::Execute)
                    .status(ToolCallStatus::Pending)
                    .content(content);
                let opened = Opened {
                    index,
                    id,
                    ended: false,
                };
                self.calls.push(opened);
                SessionUpdate::ToolCall(started)
            }
        };
        self.peer.update(update);
    }

    /// A call that already streamed code keeps showing its code
    fn unread(&mut self, index: usize, call: &Call) {
        if self.opened(index).is_some() {
            return;
        }

        let (title, kind) = match &call.error {
            Some(CallError::NoTool(name)) => (name.as_str(), ToolKind::Other),
            _ => (TOOL, ToolKind::Execute),
        };
        let id = self.next_id();
        let head = head("", call.arguments.as_deref());
        let started = ToolCall::new(id.clone(), title)
            .kind(kind)
            .status(ToolCallStatus::Pending)
            .content(vec![head]);
        let opened = Opened {
            index,
            id,
            ended: false,
        };
        self.calls.push(opened);
        self.peer.update(SessionUpdate::ToolCall(started));
    }

    fn next_id(&mut self) -> String {
        self.ids += 1;
        format!("call_{}", self.ids)
    }

    fn opened(&self, index: usize) -> Option<&Opened> {
        self.calls.iter().find(|call| call.index == index)
    }

    fn ran(&mut self, index: usize, ran: &Call) {
        let opened = self.calls.iter_mut().find(|call| call.index == index);
        let Some(opened) = opened else {
            return;
        };
        opened.ended = true;
        let id = opened.id.clone();

        let content = self.content(ran);
        let status = match ran.error {
            Some(_) => ToolCallStatus::Failed,
            None => ToolCallStatus::Completed,
        };
        let fields = ToolCallUpdateFields::new().status(status).content(content);
        let update = ToolCallUpdate::new(id, fields);
        self.peer.update(SessionUpdate::ToolCallUpdate(update));
    }

    /// Shows the saved code, which already has stray tags stripped
    fn content(&self, call: &Call) -> Vec<ToolCallContent> {
        let head = head(&call.code, call.arguments.as_deref());
        let mut content = vec![head];
        if let Some(printed) = call.output() {
            let printed = ToolCallContent::from(printed);
            content.push(printed);
        }
        let result = call.result.as_ref();
        for (path, media) in result.map(|result| &result.media).into_iter().flatten() {
            let copy = self.copies.join(&media.file);
            let Ok(uri) = Url::from_file_path(&copy) else {
                continue;
            };
            let mime = media.mime.clone();
            let link = ResourceLink::new(path.clone(), uri).mime_type(mime);
            let link = ContentBlock::ResourceLink(link);
            let link = ToolCallContent::from(link);
            content.push(link);
        }
        if let Some(error) = &call.error {
            let error = error.to_string();
            let error = ToolCallContent::from(error);
            content.push(error);
        }
        content
    }

    fn step_end(&mut self, step: &AgentStep) {
        let error = step.error.as_ref();
        let reported = !self.calls.is_empty();
        let reason = match error {
            Some(error) => error.to_string(),
            None => SKIPPED.to_owned(),
        };
        self.close_unrun(step, Some(&reason));

        if error.is_some() && !reported {
            self.notice(&reason, None);
        }
        self.progress = Progress::default();

        let interrupted = error == Some(&StepError::Interrupted);
        self.report_usage(&step.usage, step.used, interrupted);
    }

    /// Closes the calls that never ran as failed, showing the saved call as replay does
    /// and `reason` unless the call carries its own
    fn close_unrun(&mut self, step: &AgentStep, reason: Option<&str>) {
        for call in mem::take(&mut self.calls) {
            if call.ended {
                continue;
            }
            let stored = step.calls.get(call.index);
            let mut content = match stored {
                Some(stored) => self.content(stored),
                None => Vec::new(),
            };
            let unread = stored.is_some_and(Call::unread);
            if let Some(reason) = reason.filter(|_| !unread) {
                let reason = ToolCallContent::from(reason);
                content.push(reason);
            }
            let fields = ToolCallUpdateFields::new()
                .status(ToolCallStatus::Failed)
                .content(content);
            let update = ToolCallUpdate::new(call.id, fields);
            self.peer.update(SessionUpdate::ToolCallUpdate(update));
        }
    }

    /// Takes back the reported estimate of a step that was thrown away
    fn withdraw(&mut self) {
        let progress = mem::take(&mut self.progress);
        // Without metrics it doesn't count as a step
        if progress.reported > 0 {
            let update = UsageUpdate::new(self.used, self.window);
            self.peer.update(SessionUpdate::UsageUpdate(update));
        }
    }

    /// Opens the call that shows a compaction or a review
    fn think(&mut self, title: &str) {
        let id = self.next_id();
        let started = ToolCall::new(id.clone(), title)
            .kind(ToolKind::Think)
            .status(ToolCallStatus::InProgress);
        self.peer.update(SessionUpdate::ToolCall(started));
        self.thinking = Some(id);
    }

    /// The update that closes the call `think` opened with what came of it
    fn thought(&mut self, result: Result<String, &Failure>) -> Option<ToolCallUpdate> {
        let (status, text) = match result {
            Ok(text) => (ToolCallStatus::Completed, text),
            // The step that follows or the turn's end reports the interrupt
            Err(Failure::Interrupted) => (ToolCallStatus::Failed, String::new()),
            Err(error) => (ToolCallStatus::Failed, error.to_string()),
        };
        let id = self.thinking.take()?;

        let mut content = Vec::new();
        if !text.is_empty() {
            let text = ToolCallContent::from(text);
            content.push(text);
        }
        let fields = ToolCallUpdateFields::new().status(status).content(content);
        Some(ToolCallUpdate::new(id, fields))
    }

    fn compact_end(&mut self, result: Result<&SummaryStep, &Failure>) {
        let shown = result.map(|summary| summary.summary.clone());
        if let Some(update) = self.thought(shown) {
            self.peer.update(SessionUpdate::ToolCallUpdate(update));
        }
        if let Ok(summary) = result {
            self.report_usage(&summary.usage, summary.used, false);
        }
    }

    /// A finished review takes its verdict for the title, with the verdict in `_meta`
    fn review_end(&mut self, result: Result<&ReviewStep, &Failure>) {
        let shown = result.map(|review| review.reason.clone());
        if let Some(mut update) = self.thought(shown) {
            if let Ok(review) = result {
                let title = match review.verdict {
                    Verdict::Met => "Goal met",
                    Verdict::NotMet => "Goal not met",
                    Verdict::Blocked => "Goal blocked",
                    Verdict::Waiting => "Goal waiting",
                };
                update.fields.title = Some(title.to_owned());
                let verdict = (VERDICT.to_owned(), json!(review.verdict));
                update = update.meta(Meta::from_iter([verdict]));
            }
            self.peer.update(SessionUpdate::ToolCallUpdate(update));
        }
        if let Ok(review) = result {
            self.report_usage(&review.usage, None, false);
        }
    }

    fn notice(&self, text: &str, retry_in: Option<Duration>) {
        let kind = Notice::Step(retry_in);
        self.peer.notice(text, kind);
    }

    fn report_usage(&mut self, usage: &Usage, used: Option<u64>, interrupted: bool) {
        if let Some(used) = used {
            self.used = used;
        }

        // Replay has no stop reason for the turn, so interrupts can only go on the step
        let measured = Measured {
            interrupted,
            ..measured(usage)
        };
        let meta = meta_of(&measured);
        let update = UsageUpdate::new(self.used, self.window).meta(meta);
        self.peer.update(SessionUpdate::UsageUpdate(update));
    }
}

/// What steps report of their usage
fn measured(usage: &Usage) -> Measured {
    let tokens = usage.tokens;
    Measured {
        duration: Some(usage.duration),
        decode_duration: usage.decode_duration,
        input_tokens: tokens.map(|tokens| tokens.input_tokens),
        output_tokens: tokens.map(|tokens| tokens.output_tokens),
        ..Measured::default()
    }
}

fn meta_of(measured: &Measured) -> Meta {
    let value = serde_json::to_value(measured).expect("serialize");
    match value {
        Value::Object(meta) => meta,
        _ => Meta::new(),
    }
}

/// A fence longer than every run of backticks in the code keeps the code in one block
fn fenced(code: &str) -> ToolCallContent {
    let code = code.trim_matches('\n');
    let longest = code.split(|c| c != '`').map(str::len).max();
    let fence = "`".repeat(longest.unwrap_or(0).max(2) + 1);
    let text = format!("{fence}python\n{code}\n{fence}");
    ToolCallContent::from(text)
}

/// The first block of a call, which is the raw arguments when the code is unreadable
fn head(code: &str, arguments: Option<&str>) -> ToolCallContent {
    match arguments {
        Some(arguments) if code.is_empty() => ToolCallContent::from(arguments.to_owned()),
        _ => fenced(code),
    }
}

fn chunk(text: &str) -> ContentChunk {
    let block = ContentBlock::from(text);
    ContentChunk::new(block)
}

#[cfg(test)]
mod tests {
    use crate::acp::rpc::{Lines, Out, Peer};
    use crate::acp::tests::drained;
    use crate::acp::translator::*;
    use crate::agent::tests::{called, reply, scripted, Script, ScriptedModel};
    use crate::model::Finish;
    use crate::steps::tests::asked;
    use reaper::wire::GOAL;
    use serde_json::Value;
    use std::env;
    use tokio::sync::mpsc;

    fn translator(window: u64) -> (Translator, Lines) {
        let (lines, sent) = mpsc::unbounded_channel();
        let peer = Peer::new(Out::Lines(lines));
        let peer = SessionPeer::new(peer, "session-1");
        let copies = env::temp_dir().join("copies");
        let translator = Translator::new(peer, Some(window), copies);
        (translator, sent)
    }

    /// What the client ends up showing, with adjacent text joined and each call in its final state
    fn shown(messages: &[Value]) -> Vec<Value> {
        let mut items: Vec<Value> = Vec::new();
        for message in messages {
            let update = &message["params"]["update"];
            let kind = &update["sessionUpdate"];
            let text = update["content"]["text"].as_str().unwrap_or_default();
            let id = &update["toolCallId"];
            match kind.as_str().unwrap_or_default() {
                "user_message_chunk" | "agent_message_chunk" | "agent_thought_chunk" => {
                    let last = items.last_mut().filter(|last| last["kind"] == *kind);
                    let Some(last) = last else {
                        items.push(json!({ "kind": kind, "text": text }));
                        continue;
                    };
                    let earlier = last["text"].as_str().unwrap_or_default();
                    let joined = format!("{earlier}{text}");
                    last["text"] = json!(joined);
                }
                "tool_call" => items.push(update.clone()),
                "tool_call_update" => {
                    let Some(call) = items.iter_mut().rfind(|item| item["toolCallId"] == *id)
                    else {
                        continue;
                    };
                    for field in ["title", "status", "content"] {
                        if let Some(value) = update.get(field) {
                            call[field] = value.clone();
                        }
                    }
                }
                _ => items.push(update.clone()),
            }
        }
        for item in &mut items {
            if let Some(text) = item["text"].as_str() {
                item["text"] = json!(text.trim());
            }
        }
        items
    }

    /// The only difference is that code is sent in one piece, for malformed and cut-off replies too
    #[test]
    fn replay_matches_live() {
        let (mut live, mut sent) = translator(1000);
        let cut = Script {
            calls: vec![Ok("print('half".to_owned())],
            finish: Finish::Length,
            ..reply("Let me check the résumé first.\n")
        };
        let started = Script {
            reasoning: Some("The résumé check was cut off, so start smaller.".to_owned()),
            calls: vec![Ok("x = 1\nprint(x)".to_owned())],
            ..reply("Starting with the naïve version.\n")
        };
        let several = Script {
            calls: vec![
                Ok("y = 2".to_owned()),
                Ok("1 / 0".to_owned()),
                Ok("print('not run')".to_owned()),
            ],
            ..reply("")
        };
        let unknown = Script {
            calls: vec![
                Ok("z = 3".to_owned()),
                Err(("bash", r#"{"command": "ls docs"}"#)),
                Ok("print('not run either')".to_owned()),
            ],
            ..reply("Listing the café menu.")
        };
        let done = Script {
            reasoning: Some("x was set before the error.".to_owned()),
            ..reply("Done, x is 1.")
        };
        let replies = vec![
            Ok(cut),
            Ok(started),
            Ok(called("1 / 0")),
            Ok(several),
            Ok(unknown),
            Ok(done),
        ];
        let model = ScriptedModel::new(replies);
        let events = Box::new(move |event: Event| live.translate(event));
        let mut agent = scripted(model, events);
        let mut memory = AgentMemory::default();
        agent.turn(&mut memory, "Task").expect("run");
        let live = drained(&mut sent);

        let mut thoughts = Vec::new();
        for item in shown(&live) {
            if item["kind"] == "agent_thought_chunk" {
                thoughts.push(item["text"].clone());
            }
        }
        let expected = [
            "The résumé check was cut off, so start smaller.",
            "x was set before the error.",
        ];
        assert_eq!(thoughts, expected);

        let (mut replaying, mut sent) = translator(1000);
        replaying.replay(&memory);
        let replayed = drained(&mut sent);
        assert_eq!(shown(&replayed)[1..], shown(&live));
        assert!(replayed.len() < live.len(), "{replayed:?}");
    }

    /// A goal comes back as its condition marked as the goal, and its reviews as they showed live,
    /// each with its verdict
    #[test]
    fn goal_replayed() {
        let (mut live, mut sent) = translator(1000);
        let replies = vec![
            Ok(reply("Counted the cafés")),
            Ok(reply("not met\n- the naïve ones aren't counted")),
            Ok(called("print('1 naïve café')")),
            Ok(reply("Counted both")),
            Ok(reply("met")),
        ];
        let model = ScriptedModel::new(replies);
        let events = Box::new(move |event: Event| live.translate(event));
        let mut agent = scripted(model, events);
        let mut memory = AgentMemory::default();
        agent.pursue(&mut memory, "Count the cafés").expect("run");
        let live = drained(&mut sent);

        let (mut replaying, mut sent) = translator(1000);
        replaying.replay(&memory);
        let replayed = drained(&mut sent);
        let set = &replayed[0]["params"]["update"];
        assert_eq!(set["content"]["text"], "Count the cafés", "{set}");
        assert_eq!(set["_meta"][GOAL], true, "{set}");
        let verdicts: Vec<&Value> = replayed
            .iter()
            .filter_map(|message| message["params"]["update"]["_meta"].get(VERDICT))
            .collect();
        assert_eq!(verdicts, [&json!("not_met"), &json!("met")]);
        let replayed = shown(&replayed);
        assert_eq!(replayed[1..], shown(&live));
    }

    /// The goal waits for the programs still running only while a review found it so, and a
    /// blocked goal for the user until they write, also past turns programs that ended bring and a
    /// command they ran, while a met goal shows until a turn starts
    #[test]
    fn goal_states() {
        let (mut translator, mut sent) = translator(1000);
        let condition = "Make the café tests pass";
        let goal = TaskStep {
            goal: true,
            ..asked(condition)
        };
        let ruled = |verdict, reason: &str| {
            let review = ReviewStep {
                verdict,
                reason: reason.to_owned(),
                running: Vec::new(),
                usage: Usage::default(),
            };
            MemoryStep::Review(review)
        };
        let handed = || {
            let done = DoneStep {
                idle: true,
                ..DoneStep::default()
            };
            MemoryStep::Done(done)
        };
        let server = Program {
            pid: 1,
            command: "python serve.py".to_owned(),
        };
        let ran = ShellStep {
            command: "ls".to_owned(),
            shell: "sh".to_owned(),
            output: "café.py".to_owned(),
            end: Exit::Exited(0),
        };

        let mut memory = AgentMemory {
            steps: vec![MemoryStep::Task(goal)],
        };
        translator.programs(&[server]);
        let steps = [
            ruled(Verdict::NotMet, "the naïve test fails"),
            ruled(Verdict::Waiting, "the café build runs"),
            handed(),
            ruled(Verdict::Blocked, "needs the café key"),
            handed(),
            MemoryStep::Shell(ran),
            MemoryStep::Task(asked("It's Café Zoë")),
            ruled(Verdict::Met, ""),
            MemoryStep::Task(asked("Thanks")),
        ];
        translator.goal(&memory);
        for step in steps {
            memory.steps.push(step);
            translator.goal(&memory);
        }

        let told: Vec<Value> = drained(&mut sent)
            .into_iter()
            .filter(|message| message["method"] == GOAL)
            .map(|message| message["params"]["goal"].clone())
            .collect();
        let expected = [
            json!({ "condition": condition, "state": "open" }),
            json!({ "condition": condition, "state": "waiting" }),
            json!({ "condition": condition, "state": "open" }),
            json!({ "condition": condition, "state": "blocked", "reason": "needs the café key" }),
            json!({ "condition": condition, "state": "open" }),
            json!({ "condition": condition, "state": "met" }),
            Value::Null,
        ];
        assert_eq!(told, expected);
    }
}
