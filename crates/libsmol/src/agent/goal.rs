use crate::agent::compact::{squeezed, transcript_budget};
use crate::agent::{retry, text_reply, Event, Failure, Turn};
use crate::model::{ChatMessage, Purpose};
use crate::prompt;
use crate::steps::{estimate, text_bytes, MemoryStep, ReviewStep};
use crate::Result;
use reaper::wire::Verdict;
use std::time::Instant;
use tracing::info;

impl Turn<'_> {
    /// Reviews the open goal after an answer in a fresh request, giving None when no code ran and
    /// nothing came in since its last review, which would judge the same, and when interrupted
    pub(crate) async fn review(&mut self) -> Result<Option<Verdict>> {
        for step in self.memory.steps.iter().rev() {
            match step {
                MemoryStep::Action(action) => {
                    let ran = action.calls.iter().any(|call| call.result.is_some());
                    if ran {
                        break;
                    }
                }
                MemoryStep::Restarted | MemoryStep::Summary(_) => {}
                MemoryStep::Review(_) => return Ok(None),
                _ => break,
            }
        }

        let model = &*self.agent.model;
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

            let reviewer = prompt::reviewer();
            let asked = prompt::review(summary, "");
            let fixed = text_bytes(&reviewer) + text_bytes(&asked);
            let fixed = estimate(fixed);
            let output = model.max_tokens();
            let budget = match model.context_window() {
                Some(window) => transcript_budget(window, output, fixed),
                None => u64::MAX,
            };
            let transcript = squeezed(&steps, budget);
            let asked = prompt::review(summary, &transcript);
            [ChatMessage::System(reviewer), ChatMessage::user(asked)]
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

        let (verdict, reason) = prompt::judged(&reply);
        let review = ReviewStep {
            verdict,
            reason,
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
