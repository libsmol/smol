use crate::agent::compact::{squeezed, transcript_budget};
use crate::agent::{retry, text_reply, Event, Failure, Turn};
use crate::model::{ChatMessage, Purpose};
use crate::prompt;
use crate::steps::{bytes, estimate, MemoryStep, ReviewStep};
use crate::Result;
use reaper::wire::Verdict;
use std::time::Instant;
use tracing::info;

impl Turn<'_> {
    /// Reviews the open goal after an answer in a request of the reviewer's own, which later reviews
    /// of the goal go on from, giving None when interrupted and when the last review would judge
    /// the same: a blocked goal until the user writes, and any other until code ran or something
    /// came in
    pub(crate) async fn review(&mut self) -> Result<Option<Verdict>> {
        let mut moved = false;
        for step in self.memory.steps.iter().rev() {
            match step {
                MemoryStep::Task(_) | MemoryStep::Update(_) => break,
                MemoryStep::Review(review) => {
                    if review.verdict == Verdict::Blocked || !moved {
                        return Ok(None);
                    }
                    break;
                }
                MemoryStep::Action(action) => {
                    moved |= action.calls.iter().any(|call| call.result.is_some());
                }
                MemoryStep::Done(_) | MemoryStep::Shell(_) | MemoryStep::Dropped => moved = true,
                MemoryStep::Restarted | MemoryStep::Summary(_) => {}
            }
        }

        // As last seen rather than probed, since one that ends during the review stays listed
        // and still hands the goal a turn
        let running = self.worker.running();
        let model = self.agent.reviewer.as_deref().unwrap_or(&*self.agent.model);
        let request = {
            let Some(goal) = self.memory.goal() else {
                return Ok(None);
            };

            // From the goal's task on, or from the summary that took it in
            let visible = self.memory.visible();
            let start = visible.find(goal.task);
            let lead;
            let (summary, steps) = match start {
                Some(start) => (None, visible.steps[start..].to_vec()),
                None => {
                    let summary = visible.summary.map(|summary| summary.summary.as_str());
                    lead = MemoryStep::Task(goal.task.clone());
                    let mut steps = vec![&lead];
                    steps.extend(&visible.steps);
                    (summary, steps)
                }
            };

            // Each review so far ends a part of the conversation and follows it as the reviewer's
            // reply, which keeps every request the start of the next and the prompt cache matching
            let mut parts = vec![Vec::new()];
            let mut reviews = Vec::new();
            for step in steps {
                match step {
                    MemoryStep::Review(review) => {
                        reviews.push(review);
                        parts.push(Vec::new());
                    }
                    step => parts.last_mut().expect("part").push(step),
                }
            }

            let reviewer = prompt::reviewer();
            let request = |texts: &[String]| {
                let mut messages = vec![ChatMessage::System(reviewer.clone())];
                // A transcript cut in the middle comes as one part, without the reviews it held
                let last = texts.len() - 1;
                for (index, text) in texts.iter().enumerate() {
                    let lead = summary.filter(|_| index == 0);
                    let review = reviews.get(index).filter(|_| index < last);
                    let ran = review.map_or(&running, |review| &review.running);
                    let asked = prompt::review(lead, text, ran);
                    messages.push(ChatMessage::user(asked));
                    if let Some(review) = review {
                        let ruled = prompt::ruled(review);
                        messages.push(ChatMessage::Assistant {
                            text: ruled,
                            reasoning: None,
                            sealed: None,
                            calls: Vec::new(),
                        });
                    }
                }
                messages
            };

            let blank = vec![String::new(); parts.len()];
            let unfilled = request(&blank);
            let fixed = bytes(&unfilled);
            let fixed = estimate(fixed);
            let output = model.max_tokens();
            let budget = match model.context_window() {
                Some(window) => transcript_budget(window, output, fixed),
                None => u64::MAX,
            };
            let texts = squeezed(&parts, budget);
            request(&texts)
        };

        self.sink.event(Event::Review);
        let interrupt = &self.agent.interrupt;
        let started = Instant::now();
        let mut tries = 0;
        let (reply, mut usage) = loop {
            let replying = text_reply(model, interrupt, &request, Purpose::Review);
            let (replied, usage) = replying.await;
            let failure = match replied {
                Ok(reply) => break (reply, usage),
                Err(failure) => failure,
            };
            if retry(&mut tries, &failure, interrupt, &mut *self.sink).await {
                continue;
            }

            // The turn ends on either, and the session logs how
            self.sink.event(Event::ReviewEnd(Err(&failure)));
            return match failure {
                Failure::Interrupted => Ok(None),
                Failure::Model(error) => Err(error.into()),
            };
        };
        // Covers the time spent waiting to retry
        usage.duration = started.elapsed().as_secs_f64();

        let (mut verdict, reason) = prompt::judged(&reply);
        // Nothing would hand the goal a turn
        if verdict == Verdict::Waiting && running.is_empty() {
            verdict = Verdict::NotMet;
        }
        let review = ReviewStep {
            verdict,
            reason,
            running,
            usage,
        };
        self.memory.steps.push(MemoryStep::Review(review));
        let Some(MemoryStep::Review(review)) = self.memory.steps.last() else {
            panic!("review");
        };
        let ruling = prompt::ruling(verdict);
        let seconds = review.usage.duration;
        info!("goal: reviewed, {ruling} [elapsed={seconds:.1}s]");
        self.sink.event(Event::ReviewEnd(Ok(review)));
        self.sink.saved(self.memory);

        Ok(Some(verdict))
    }
}
