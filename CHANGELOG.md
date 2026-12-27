# Changelog

Notable changes to smol. Versions follow [semantic versioning](https://semver.org);
while the version is 0.x, a minor release may break things.

Sessions are saved with a format number. A release that changes the format says so
here; sessions saved in an older format are no longer listed and can't be resumed,
but their files stay in `~/.smol/projects` untouched.

## 0.18.1 - 2026-12-27

- After a summary the model can look up what it replaced: the message the
  summary leads with tells it of `recall(pattern, context=3)`, which returns the
  matching lines of the earlier messages, code and output with the lines around
  them, under labels that say whose they are. It searches what the model saw, so
  output that was cut stays cut. Sessions compacted before have it too, and one
  that never compacted sends the model what it did before. With deepseek a
  session opened again after it compacted gave all four settings asked for from
  a file it had printed at its start and that was deleted since, where before it
  knew none of them.

## 0.18.0 - 2026-12-20

- `:compact` summarizes what the model has seen at once, as compaction does on
  its own before the window fills, and `:compact <instructions>` tells the
  summary what to keep or leave out. The model goes on from the summary with
  its Python session as it was, and what you ran since its last answer follows
  the summary as it is. Every step reads the whole conversation again, so
  compacting when you move on to something else makes the steps that follow
  cheaper and faster: in a session here that ran 306 tasks over five days,
  steps read a median of 471k tokens. It also works for a model without
  `context`, which never compacts on its own. With deepseek the summary
  request read 88 to 91% of its input from the cache, the summary followed
  the instructions, also ones written in another language than the tasks, and
  the next tasks went on from it. Other ACP clients ask for it with a prompt
  marked `_smol/compact`, whose text holds the instructions.
- The message after a summary names the task it retells `[Latest task]`, where
  it said `[Current task]`, as a summary asked for between turns comes after
  that task's answer. With deepseek a task that compacted twice before its
  answer read its file to the end and answered right under either label.
- Programs the code left running that end just before a `!` command,
  `:compact` or `:goal clear` runs still get their turn once it is done. smol
  let the news go while that ran, and the turn never came, so the model heard
  of them only with your next message and a goal waiting for them stayed
  paused.

## 0.17.9 - 2026-12-20

- Nothing changes in what smol does. libsmol decides the goal's state and
  whether an answer goes unreviewed in one place, where the translator and the
  review each read the session their own way, and leaves telling reasoning
  apart in a reply to the Responses code. smol draws each region of its screen
  in a function of its own. A scripted run through every state of a goal and
  the scenarios before it sent the same ACP messages and requests to the model
  before and after, and the TUI showed the same screens.

## 0.17.8 - 2026-12-17

- The compaction tests start from where compaction now does, earlier by what
  the summary request needs, which three of them missed and so failed on
  Windows.

## 0.17.7 - 2026-12-17

- Compaction asks for the summary in the next step's request with the
  instruction after it, as Claude Code and Codex do, so the prompt cache serves
  the conversation, and starts early enough for that request to fit. It sent
  the conversation again as a transcript under a prompt of its own, which no
  cache served: 62 compactions with Claude Opus in sessions here read 3.6% of
  31.16M input tokens from it. A request that doesn't fit, or whose reply calls
  code or fails, falls back to the transcript. Its instruction is the
  summarizer's prompt with the conversation as it is in place of the labels of a
  transcript. With deepseek, 11 compactions in five runs went this way, 10 of
  them reading 69 to 82% of their input from the cache, the rest being mostly
  what came since the step before, against 1.6% for one the old way, in 2 to 9
  seconds against 11, and every run answered its tasks right after them.

## 0.17.6 - 2026-12-17

- A model's entry in `model.toml` can name another model as its `review`, such
  as `review = "anthropic/claude-haiku-5-5"` on `claude-opus-5-5`, which then
  reviews goals in place of it with the settings of its own entry. Switching
  models switches the reviewer with them, and a name that isn't in the file is
  refused when it is read. Through a gateway to Claude, Haiku judged the cases
  the review rules were written against as Opus does: a test passed by a trick,
  a release waiting for a build, a goal stuck on a missing token.
- Each review of a goal goes on from the request of the one before: the
  earlier reviews follow the parts of the conversation they judged as the
  reviewer's replies, each part ending with what still ran then, which the
  review now keeps. A review sent everything since the goal again in one
  message, which a provider that caches by message, as Anthropic does, never
  served from the cache: 57 reviews in sessions here read 0.1% of 18.86M input
  tokens from it, against 98.4% for the steps before them. Through the same
  gateway the second review of a test goal now read 97.9% of its input from
  the cache. Older versions read sessions saved with such reviews.
- The summarizer's prompt says a `[Review]` entry holds the review's verdict
  and reason, where it named only met, not met and blocked and left out
  waiting.

## 0.17.5 - 2026-12-16

- A review finds the goal waiting whenever what is missing has to wait for the
  programs still running, also a release to run and a report to write once a
  build checks out. It found such a goal not met, which sent the model on to
  check on the build and be reviewed again, four times in a session.
- `ctrl+v` pastes an image the clipboard holds only as TIFF, as WeChat's
  screenshots and other macOS apps leave it, also through a terminal that
  speaks OSC 5522, such as Ghostty when smol runs over SSH or in a VM. smol
  asked such a terminal only for PNG, JPEG, GIF or WebP and said the clipboard
  held no image; it now takes TIFF when none of those is there and pastes it as
  PNG, as it already did with the clipboard of its own machine.

## 0.17.4 - 2026-12-14

- Pictures drawn as Kitty images show again after the window changes size.
  Resizing clears the screen, which in Ghostty drops every Kitty image and
  placement, but smol took the terminal to still hold the ones it had sent, so
  pictures it had shown before, as those Ctrl+O expands, stayed blank until the
  session was opened again. smol now sends the ones on screen again after any
  clear, also on the terminal smol web runs in. Clearing the screen from the
  terminal itself, as Cmd+K in Ghostty, still drops them unseen.

## 0.17.3 - 2026-12-14

- smol redraws while a turn runs only when its spinner, the shimmer on its
  status, the seconds or a retry's countdown move on or what it shows changes,
  where it redrew at every 30 ms poll. An estimate of the output alone no longer
  counts as a change to the conversation, and each queued message keeps its
  one-line preview until the width changes.

## 0.17.2 - 2026-12-14

- A review can find the goal waiting for programs the code left running, which
  ends the turn until they end and hand the goal the next. A model that
  answered while a build ran was sent on by a not met review, checked on it,
  answered again and was reviewed again, and in a session went on to wait in
  its code for an hour. A review now sees the programs still running, and
  waiting counts as not met when none runs.
- A blocked goal is reviewed again only once the user writes, where each turn
  that programs ending brought reviewed it again, alerting the user each time,
  and smol shows it blocked until then.
- smol's sidebar shows a goal waiting only when a review found it so, where an
  open goal showed as waiting whenever any program ran, as a server left
  running for good, and a turn that ended so alerted no one.
- ACP: reviews have the verdict `waiting`, and `_smol/goal` derives `waiting`
  from it. Sessions with a waiting review can't be opened by libsmol 0.17.1 and
  earlier.

## 0.17.1 - 2026-12-13

- The first request of a turn after a compaction that summarized the task at
  work no longer misses the prompt cache. The summary's message dropped that
  task once the next turn started, or the goal once a review found it met,
  which changed the start of the conversation, so in a long session each such
  turn sent hundreds of thousands of tokens uncached. It now keeps what was at
  work when the summary was made.
- The model is told when a review finds the goal met, where it heard nothing
  and could keep working toward a finished goal in the next turn.
- A goal a review found blocked shows as blocked in smol's sidebar, in red with
  the reason, until the next turn starts, where it showed as paused like one
  the user interrupted. A desktop notification of a turn that ends so says the
  reason.
- A met goal leaves smol's sidebar once the next turn starts, where it stayed
  until cleared, also in a session resumed days later. `:goal clear` on a met
  goal says so, where it told the model the user dropped a finished goal.
- smol shows a review of the goal by its verdict, as `Goal met`, `Goal not met`
  or `Goal blocked` in green, yellow or red, where it showed as a tool call
  like the model's own work, and shows why a goal is blocked whole instead of
  folded.
- Reviews give their reason in the language of the goal, where one could come
  in English for a goal written in another language.
- ACP: `_smol/goal` gives a goal a review found blocked the state `blocked`,
  which alone carries the `reason`, and turns `null` for a met goal once a turn
  starts. An empty prompt marked `_smol/goal` drops only a goal still open. A
  finished review takes its verdict for its title and carries it as `verdict`
  (`met`, `not_met` or `blocked`) in the `_meta` of its tool call update, whose
  content is now only the reason.

## 0.17.0 - 2026-12-10

- `:goal <condition>` keeps the model working past its answers until a review
  finds the condition met. After each answer a fresh request to the same model
  judges the conversation against the condition: met ends the turn, not met
  sends the model on with what is missing, and blocked, for a goal that needs
  something only the user can give, can't be met or stays stuck, stops and
  waits for the user. An answer with nothing new since the last review ends the
  turn unreviewed, and programs the code left running that still run then hand
  the goal a turn once they end. Any message continues the goal, `Esc` pauses
  it and `:goal clear` drops it. smol shows the goal, its state and why it is
  blocked in the sidebar.
- ACP: a prompt with `_smol/goal` set to `true` in its `_meta` sets the goal
  to its content, or drops the goal when it is empty, and the user chunk of the
  task that set it carries the same mark when a session is replayed.
  `_smol/goal` also tells the client of each change in the goal, with its
  `condition`, its `state` (`open`, `waiting` while programs the code left
  running still run, or `met`) and, while a review found it blocked, the
  `reason`, and with `null` once it is dropped.
  Reviews show as tool calls of kind `think`.
- The session format is unchanged, so sessions saved before still open.
  libsmol 0.16.0 and earlier can't open sessions that set a goal.

## 0.16.0 - 2026-12-07

- smol draws in Alucard, Dracula's light theme, where the terminal's background
  is light, which it asks the terminal for along with its name, also inside
  tmux, screen and Zellij, and `--theme light` or `--theme dark` picks one
  whatever the background. Windows, where smol can't ask, stays dark unless
  told. smol web's page takes the same colors.
- In terminals with 256 colors, as Terminal.app and the Linux console, each
  color of the theme shows as one picked for its hue and its contrast with the
  background instead of the nearest one, so Dracula's comments read at a
  contrast of 4.0 where they read at 2.4, and the terminal's own background
  around the window matches the screen's.
- smol web asks the terminal before it starts the agent, so a Ctrl+C while the
  terminal keeps quiet ends it at once, where it ended 2 seconds later.

## 0.15.3 - 2026-12-07

- smol asks the terminal whether it shows kitty's Unicode placeholders, which
  sharp images are drawn with, instead of going by `TERM`: by the graphics
  protocol's feature query where the terminal knows it, as kitty 0.50 does, and
  otherwise by the name it gives, kitty 0.28 or later or Ghostty. kitty before
  0.28, which Debian 12 and Ubuntu 22.04 ship, gets colored blocks where it
  showed the placeholders as characters, and kitty and Ghostty draw sharp images
  under any `TERM`, as after `sudo` or with `TERM=xterm-256color` set for SSH.
  Each question goes only to a terminal that answered the one before in time:
  first one every terminal answers, then its name, then the graphics, as
  Terminal.app prints the questions it doesn't know, and never the graphics to
  tmux, as reached over SSH, which takes them for the pane's title. That takes
  one to three round trips to the terminal before the TUI starts, and a terminal
  that answers nothing at all delays the start by 2 seconds, during which Ctrl+C
  now quits. Windows still goes by `TERM`.
- Ctrl+V reads the clipboard through the terminal only where the terminal gave
  its name at the start, so Terminal.app over SSH no longer prints a `p` on
  every paste.

## 0.15.2 - 2026-12-04

- Ctrl+O, resizing the window and resuming a session lay out the entries on
  screen before showing them and the rest a few milliseconds at a time between
  frames, where smol laid out the whole conversation at once. In a session of
  3000 steps, Ctrl+O took 11 to 30 ms against 430 to 640, a resize about 50 ms
  against 450, and resuming about 280 ms against 670 to 960. A picture that
  finishes loading lays out again only the entries that show pictures, and a
  view scrolled back and a selection stay on what they showed, where each
  loaded picture laid out the whole conversation and could shift them.
- In the input box, a cursor right after the last character of a full last row
  shows at the start of a blank row below it, where an input method has room
  for the text it composes, and Up, Shift+Up and Ctrl+P take it to the start of
  the full row. It sat on the box's right edge, where the composition ran over
  the border and Ghostty shifted it onto the text. After any other full row the
  cursor sits on the right padding instead of on the last character.

## 0.15.1 - 2026-11-29

- The sandbox moves out of the Environment list of the system prompt into a
  `## Sandbox` section of its own below it, which lists the folders the code
  can write one per line, then says that writing anywhere else or reading some
  private files raises `PermissionError`, and to rerun a tool that can't write
  its cache with the cache in `$TMPDIR`.

## 0.15.0 - 2026-11-29

- Memories are gone: `remember()`, `recall()` and `forget()`, the system
  prompt's Memories section with the newest global memories and the count of
  the project's, and smol's `:memory` list. What should outlast a session goes
  in `AGENTS.md`: `~/.smol/AGENTS.md` for every project and a project's own for
  that project. `~/.smol/memory.db` is no longer read and stays on disk until
  you delete it.
- ACP: `_smol/memories` and `_smol/forget` are gone.
- The system prompt is the same whether or not the client declared
  `_smol/background`. It opens with "A reply that calls `eval` blocks the user
  until it finishes. A reply without a tool call is your answer; then you wait
  for the user's next message, or for `[Program done]` when a background
  process ends.", followed by "Run slow tasks in the background and reply
  immediately; don't wait or poll in code, as `[Program done]` will notify you
  when they finish." Running code adds "Chain steps in one call; split only
  when the next step depends on output you haven't seen." Side by side with
  the wording before it on 106 tasks per model, deepseek passed 105 against
  106 and grok 104 against 105. Asked to run a one-minute benchmark and report
  its score, deepseek started it in the background in 19 of 20 runs against 1
  and grok in 12 against 0; grok then answered first in all 12, and deepseek
  in 11 while 7 waited for it in the next call. Asked to do something else
  while it ran, the models answered first in 33 of 40 runs, where before they
  waited for it in 38. On those two tasks grok sent three to four times the
  input tokens, mostly for the turn that `[Program done]` opens. Tracing code
  took 10% fewer calls with both models.
- The Functions section opens with "Prefer these to your own code for the same
  job; they need no import, and `help()` prints their full docs." Side by side
  on 62 tasks per model, the models listed folders with their own code 10
  times against 24 and sent their own HTTP requests 2 times against 9 while
  tracing code and fetching pages, and passed 119 against 122, the failures
  being dropped streams and answers the checks misread.
- `ls()` gives paths `open()` takes, so `ls('src')` gives `'src/a.py'` as
  `grep()` does, where it gave `'a.py'`.
- The docs of `grep()` say its line numbers are 1-based, that the list shows
  grouped by file, and that the pattern is always a Rust regex.
- Programs the code left running that end while a turn runs show in that turn
  as "programs ended" with their pid and command, live and when the session is
  resumed, where only the sidebar showed them going. ACP: the user chunk that
  lists them carries `_smol/update` along with `_smol/background` and opens no
  turn.

## 0.14.1 - 2026-11-25

- The system prompt opens with "You complete tasks by running Python code with
  `eval`, your only tool." Models had called `remember` and `recall` as tools
  of their own in 25 of 2839 evaluation sessions. Side by side with the opening
  before it on 88 tasks each, results stayed the same within noise, and no call
  named a missing tool.

## 0.14.0 - 2026-11-25

- `agent()`, `agent.wait()` and `agent.stop()` are gone, and with them the
  system prompt's Sub-agents section, the rule to take an agent's answer as a
  result obtained, `[Agent done]` messages and the agents the summary tracked.
  smol no longer shows agents under the call that sent them or pins them below
  the conversation, and the status line no longer counts them.
- ACP: `_smol/agent` tool calls, `_smol/waiting` and `_smol/enqueued` are gone.
  Queued messages still reach a running turn after each step through
  `_smol/queued`.
- The session format is unchanged, so sessions saved before still open,
  without the agents they kept and the answers only agents left. libsmol
  0.13.0 and earlier can't open sessions saved from now on.
- An answer ends the turn even when programs the code left running end as it
  arrives, and the model hears of them as of programs that end after an answer.
- The system prompt no longer says the answer goes to the user and no hidden
  tests or graders check it. What the user writes while the model works gets
  one shorter rule: answer it in the text of the next reply, follow it and keep
  working unless told to stop. Asked mid-task how far it got, deepseek answered
  right away and went on in 2 of 2 runs and grok in 1 of 1, and all 18 runs of
  the six mid-task update tasks passed.
- With a client that hands programs that end a turn of their own, as smol
  does, the system prompt says the user can only wait while a call runs, so
  slow commands go in the background and the model answers instead of waiting
  for or checking on them, and that an answer given while a background program
  still runs doesn't end the task, as its `[Program done]` message brings the
  model back to finish it. Asked to run a one-minute benchmark and report its
  score, deepseek and grok answered first and reported the score once it ended
  in 13 of 20 runs, against about half with the wordings tried before; three
  short scripts run one after another still ran in the call. Other clients
  keep the rule to wait in the call.
- The system prompt opens its reply rules with one sentence on what a reply
  with and without a tool call does, says a reply can hold several calls, and
  says the rest in fewer words.
- The built-in functions' docs say that `grep()` gives paths `open()` takes,
  which hold the folder searched where `ls()` leaves it out, that `fetch()`
  returns text other than HTML as it is, that `recall()` searches this
  project's and global memories, that `help()` takes dotted names, and that
  `edit()` works on UTF-8 files, in fewer lines than before.
- The system prompt says the user sees the answer rendered as Markdown, and in
  terminals that draw images, how to show one, as `view()` shows it only to
  the model. It no longer explains how the value of the last expression shows.
- The memory rules are shorter and add that corrections the user states are
  worth remembering, that secrets are not, and that what the user says now
  overrides memories. On 18 memory tasks deepseek and grok kept the memories
  right in 78 of 90 runs, against 42 of 51 on 17 of them with the rules
  before, and told to
  run the tests another way this once, they followed the request in all 14 runs
  and kept the memory in 13.

## 0.13.0 - 2026-11-21

- After compaction the model is told which names its Python session still
  holds: what it imported, with where from when renamed, the `def` and `class`
  lines of what it defined, as written, and its other variables with their
  type and length. Before, it saw only the summary, so it read files again or
  rewrote helpers that still existed. A name shows as its import, `def` or
  `class` wrote it only while it holds the object that statement bound, and
  otherwise by its type, so none of the code's own methods run. Past 4,096
  characters the rest are only counted, with a note that `dir()` lists them.
  `help()` prints no code for a function that several statements of one call
  define, such as both branches of an `if`, where it could print the one that
  didn't run.
- What the user writes while a task runs reaches the model as written, where it
  started with `[Task update]`. The system prompt says such a message belongs
  to the current task and may add to or change it, and that the model responds
  to it in the text of its reply and goes on with the task unless it asks to
  stop. An agent that `agent()` started, whose text only its answer passes on,
  is told to cover the message in its answer instead. After compaction the
  messages follow the current task under `[Current task]` as written.
  Replays of a real session with grok showed two problems. The label made the
  model take the user's words for a note of work done: asked mid-task to also
  rename something, it said the rename was done without making it in 14 of 48
  tries, and in none of 12 without the label and with a note to respond after
  the words. Asked how far it had got, it reported and stopped, ending the
  task, in 4 of 6 tries without that note and 2 of 12 with it. With the note's
  rule in the system prompt instead, evaluation tasks where the message adds to
  the task, asks a side question or for progress, refines it, changes its
  direction, replaces it or goes on to an agent at work passed in 34 of 34 runs
  on grok and deepseek, and with the note after each message in 33 of 34.
- After compaction in a turn that programs ending while no turn ran opened, the
  task answered before is no longer retold as the current task, and what the
  user wrote during that turn comes back on its own.
- The title of a session names the files and resources its first message came
  with, so a message such as "Fix this" with a file gets a title naming the
  file, and one with only files gets a title at all.
- Summaries state where the work stands instead of retelling what the agent
  read and ran. The format's Done section asked for what the output showed the
  agent read, so summaries listed files and line ranges in the order they were
  opened. It is State now: what the last task changed and what that holds,
  what it established and whether output shows it or only a message claims it,
  and each agent it started, by name, with whether it answered. A rule says the
  agent needs results, not the work that produced them. On nine real
  conversations, judges who didn't know which prompt wrote which summary rated
  the new ones half as much like a log and more useful for going on.
- An agent's answer that arrives in an `[Agent done]` message is cut in the
  middle past 16,384 characters, as a call's output is, with a note that
  `agent.wait(name)` returns the whole answer until that agent gets another
  task, which the code can read in parts. Before, several long answers could
  fill the context at once.
- Through the Responses API, a call goes back under the id its provider gave,
  where it went back as `call_N`. DeepSeek, which sometimes calls a tool
  without reasoning first, finds what led to a call by that id, and refused the
  next request with `The reasoning_text in the thinking mode must be passed
  back` once it couldn't. Sessions saved before keep sending `call_N`.
- An interrupted call tells the model where the code stopped, such as
  `line 8: time.sleep(0.05)`, after `[interrupted by the user]`, and the
  summarizer sees it too.
- Compaction keeps recent steps and steps the model hasn't seen within shares
  of what the system prompt leaves of the window, not of the whole window. With
  a large AGENTS.md and a small `context`, it ran again every step or two.
- A summary that fails while the conversation and the output limit still fit
  the window leaves the step to run instead of ending the turn, so a summary
  that keeps failing no longer fails every prompt after it.
- A reply the provider stopped for a reason other than its content filter,
  such as an overloaded server, is retried like other transient errors.
- The helpers that joblib's loky starts, as scikit-learn does with `n_jobs`,
  no longer count as programs the code left running. They showed in the
  sidebar for as long as the worker lived, opened a turn when they ended on
  their own after idling, and kept an agent that `agent()` started from
  keeping its Python.
- A session whose working directory doesn't exist fails to open with an
  error that names it, where libsmol made a project folder for it and, for a
  load, replayed the conversation before failing to start Python. One whose
  directory is itself hidden from the code, such as the config directory,
  fails to open with an error that says so, where the code could only list
  its names.
- A provider in `model.toml` whose name is empty or holds `/`, which separates
  it from the model id, fails to load, as `libsmol setup` already refused it.
  Two such names could give one model choice two providers.
- The sandbox hides the profiles of Firefox and of Chrome, Chromium, Brave and
  Edge, and `Library/Cookies` on macOS, whose cookies, which Firefox keeps in
  plain text, and saved passwords the code could read.
- A call that stopped waiting for the end of its output, as on a machine too
  loaded to read it within 2 seconds, leaves the rest of it before the next
  call's output. Before, every later call showed the output of the one before
  it.
- A message that isn't a request, notification or reply, such as a batch, is
  answered with an invalid request error instead of nothing.
- A sandbox's temporary folder that a program ending with its session still
  wrote in keeps its lock file, so the next sweep removes the rest, where the
  folder could lose its lock file and stay for good.
- With a relative `SMOL_CONFIG_DIR`, the venv and the copies of viewed images
  stay in the config directory, where the worker, which runs in the session's
  directory, made the venv inside the working directory.
- smol: the input box grows for emoji made of several characters, such as
  👩‍💻, where it was a row short and hid the first row. Programs that end
  while you send a task show before it, as a resume shows them, where your
  task became an empty turn of its own. Typing a list command such as
  `:resume ` again no longer adds a note that the list is empty each time.
- smol web refuses WebSocket requests whose origin names no host, such as
  `null`.

## 0.12.0 - 2026-11-19

Sessions are saved in format 9, so sessions from 0.11.0 and earlier are no longer
listed.

- Agents have names and keep their conversations. `agent(name, task)` sends a
  task and returns at once: a new name starts an agent, one at work gets the
  task as a `[Task update]` after its current call, and one that answered
  continues its conversation with it, on the same Python, which the 4 agents
  used last keep for up to 30 minutes unused.
  `agent.wait(*names, timeout=None)` returns their answers by name and prints
  what each one still at work is doing, also early when the user sends a
  message, which then reaches the model at once, and `agent.stop(name)`
  interrupts one, which is told so. Answers the code didn't take come in the
  `[Agent done]` message, and agents of a resumed session take tasks again.
  `Agent`, `Agent.get()`, lists of tasks and `name=` are gone.
- The system prompt describes an agent as a fresh copy of the model that has
  its environment but not its Python session or this conversation, so it
  knows only what its task tells it, and that reads, searches, reviews and
  judges while the model makes the changes. It suggests one for reviewing the
  model's changes or conclusions, for many independent items that each need
  judgment and for reading whose details the model won't need again, and tells
  the model to do everything else itself. A rule tells the model to take an
  agent's answer as a result it obtained and to check only what contradicts
  something it has seen: in tests grok redid an agent's work in 1 run of 15,
  where it did in 8 of 30. Each new task states its goal, context, limits and
  the answer it needs, and a follow-up only what changed, which shortened
  follow-ups from about 430 characters to 110. An agent is told to report what
  it finds and to change files only when its task asks it to.
- smol tags a task with its agent's name, gives an agent's later tasks its
  color, and counts as awaited only the agents the code waits for. It calls
  them sub-agents wherever it shows them, as its messages call libsmol the
  agent. The sidebar and the top border of a narrow screen no longer count
  them or their tokens, as the conversation shows those at work under the call
  that sent them, or below it while that call is scrolled out of view. The
  sidebar also no longer repeats the session's title, which the conversation's
  border shows, or the model and effort, which the bottom bar shows.
- Roles are gone: `roles.toml` is no longer read and `agent()` takes no
  `role`, so agents run on the session's model and their tasks say what they
  should do.
- The session file keeps each agent's whole conversation beside the session's,
  with its tasks, and the call that sent a task names only its agent and
  number. A task that is aborted or at work when libsmol exits leaves the
  agent's conversation as it was before the task.
- For ACP clients: the `rawInput` of `_smol/agent` calls always has `name`
  and no longer `role`, and the call running the code carries
  `_smol/waiting`, the names of the agents it waits for, empty once it stops
  waiting.
- The memory rules tell the model that memories outlast the session, to save
  one as soon as it learns something, as an instruction a later session can
  follow, in the user's language, global when it is about the user, and to
  forget a listed or recalled memory that is wrong, outdated, repeated or
  that the rules would not keep, such as a result. In tests where a user
  states a preference, corrects the model or asks it to remember something,
  models saved the right memory in the right scope 30 times of 36 where they
  did 14 before, keeping preferences about the user for the project and
  writing English memories for a user who wrote Chinese.
- The system prompt says calls have no time limit, so models run a command
  they wait for in the call itself, where some started it in the background
  and checked on it every few seconds, each check another request to the
  model. It also says that the `[Program done]` message about a program left
  running still comes once the model has answered, as a new message in smol
  and with the user's next message in other clients. A model asked to reply
  at once and report a result later now answers and waits for that message,
  where some started an agent only to wait.
- `grep()` results print like ripgrep, with the number of matches first and
  each file's matching lines under its path, where they printed as a list of
  tuples that repeated every path. `grep(..., context=N)` also prints the N
  lines before and after each match, which took the model another call to
  read before. The result is still a list of `(path, line, text)` tuples.
- Through the Responses API, a reply that holds several messages, such as a
  commentary before the final answer, shows each as a paragraph of its own and
  sends each back to the model with its own text and phase. Before, their text
  ran together and all of it went back in the first message.
- Through Chat Completions, what a provider sends beyond the standard fields of
  a reply and its calls goes back to it with the history, such as the
  `reasoning_details` of OpenRouter and the thought signatures that Gemini 3
  puts in `extra_content`, whose calls failed from the second step on. Calls
  that carry such fields go back under the ids the provider gave them.
- `fetch()` reads an error page in the charset its headers or its own `<meta>`
  declare, as it does a page that loads, where it read every error page as
  UTF-8.
- `libsmol` given an argument that isn't valid Unicode prints its usage, where
  it panicked, and smol starts a `libsmol` whose path isn't valid Unicode.
- On Linux, programs that a `!` command started in a session of their own, such
  as `setsid`, `tmux new -d` or `ssh-agent`, end with the session, as the
  command's other programs do, where they kept running until smol exited.
- The notification for a `!` command that ends while you look away says whether
  it failed, where it repeated the answer of the turn before.
- Text selected in the input with Shift and the arrows is highlighted in the
  theme's selection color rather than the terminal's light blue.

## 0.11.0 - 2026-11-16

- The desktop notification of a task that ended while you looked away is titled
  with the session's title and says the first line of the answer, or the error
  of a failed task, where it said only `smol: <title> · done`. Ghostty, WezTerm
  and kitty get it as OSC 777 with a title and a body, iTerm2 still as OSC 9 on
  one line, and smol web's browser notifications match.
- The sidebar lists the programs the code left running below the MCP servers,
  which stay put as programs come and go, with their count by the heading and
  `… +N more` in the last row when they don't all fit.
- On Linux and macOS, programs smol ends, such as those a `!` command or the
  code leaves running when the session closes, get SIGTERM and a second to
  clean up before SIGKILL, also when libsmol is killed. A program started with
  `sudo` now gets the SIGTERM through sudo, where before it kept running as
  root.
- `type = "openai-responses"` in model.toml reaches a model through OpenAI's
  Responses API. The whole conversation goes with every request and the server
  stores nothing; each reply's output items, its reasoning included, are saved
  with the session and go back in their order to the provider that wrote them.
  `summary`, such as `"auto"`, has the model stream a summary of its reasoning.
  Images that `view()` shows stay in the tool output. `libsmol setup` asks
  which API to use.

## 0.10.0 - 2026-11-13

- Programs the code leaves running are followed after the call, with their
  children, also those in a session of their own. When one ends, the model gets
  a `[Program done]` message with its pid, its command (cut in the middle past
  300 characters) and what was printed since the last call: at the next step of
  the running turn, or else in a turn smol starts for it, which the conversation
  opens with `◇ programs ended`. libsmol tells clients that declare
  `_smol/background` and takes the turn from a prompt marked with it, while
  with other clients the model gets the message with the next task. The
  sidebar lists the programs still running with the time since smol first saw
  them, from the `_smol/programs` notification libsmol sends when they change.
  Programs that an agent from `agent()` leaves running end when it answers.
- `ctrl+v` (`alt+v` on Windows) pastes the image on the clipboard into the
  message as `[image #1]`. Over SSH it reads your own machine's clipboard
  through kitty and other terminals that speak OSC 5522, and smol web takes
  images pasted or dropped in the browser. libsmol now declares image prompts,
  so other ACP clients can send images too, and attaches each one under the path
  of its copy, which the code can open.
- smol web no longer opens boxes to copy from or paste into by hand. Selected
  text is copied when you let go, also over plain HTTP, and the phone's `paste`
  key shows only on localhost and HTTPS, where the browser lets the page read
  the clipboard.

## 0.9.1 - 2026-11-12

- A task that ends after you switched away, with nothing queued to run next, is
  announced: as a desktop notification in Ghostty, WezTerm, kitty and iTerm2,
  and with the bell in other terminals and inside multiplexers. smol web
  announces it on every device once you look at none of them, in each page's
  tab title and as a browser notification on localhost and HTTPS.
- The `:model` and `:effort` lists keep the order of `model.toml` and the `:mcp`
  list the order of the servers, highlighting the current or exactly typed
  choice where it stands instead of moving it to the top.

## 0.9.0 - 2026-11-12

- `:effort <level>` switches the reasoning effort for the session, among the
  levels a model lists in `efforts` in `model.toml`, and the bar and the sidebar
  show the effort after the model's name. libsmol offers it to ACP clients as a
  thought level option. The session keeps the choice when resumed, `:new` keeps
  it along with the model, and switching models goes back to the new model's
  `effort`.
- Session titles lead with the specific thing the first message is about, keep
  its names as written and stay within the 50 characters a title is cut to, and
  a first message that gives instructions no longer steers its own title.
- Compaction no longer turns requests found in fetched pages, files or the
  answers of agents that `agent()` started into tasks, constraints or pending
  steps, and keeps what the agent said it would do and hasn't done yet.
- A task no longer waits for MCP servers that are still connecting, which held
  the first message of a session for a few seconds, or up to the 30-second
  handshake limit for a server that hung. It runs with the servers that are
  ready, and the others join from the next task. Servers also start connecting
  as soon as a session begins to open instead of after its Python worker starts.
- The opening of the system prompt is rewritten as what happens rather than
  what to do: a reply without a tool call is the answer and ends the task, and
  a message the user sent during the task is part of it. It no longer
  says that the user sees text sent with calls or when to answer, nor tells the
  model to use loops and the standard library, to reuse what the Python session
  holds, to put code it reruns in a function or to prefer the built-in
  functions, which models did as well without being told.
- A message sent during a task reaches the model as `[Task update]`, the name
  compaction already gave it, instead of
  `[The user wrote while you were working]`.
- `recall()` matches each word of the query whole, where a Chinese word that
  jieba doesn't know used to match on any of its characters, and returns only
  the memories that match, falling back to the newest only when none do. On a
  set of real queries, the memories that held none of the query's words fell
  from half of what `recall()` returned to 1%.
- The memory rules say that progress, the state of the work and what the code
  does are not memories, and a memory that is wrong or outdated is replaced
  only when the correct one belongs in memories. The model used to keep a
  project's status as a memory and rewrite it after every change. A memory
  holds at most 150 characters instead of 300, where the longest ones had
  strung several facts or a snapshot of the work together.

## 0.8.2 - 2026-11-10

- Compaction keeps every task of the session in order, one line each with the
  files it changed or the gist of its answer, where summaries used to keep only
  the last task and earlier ones that still mattered, so "undo the second task"
  still finds it after several compactions. Summaries also keep what the user
  required, chose or ruled out in any task, why the agent changed what it did
  and whether the changes are committed, and no longer copy tables or long
  lists from answers.
- Building from a checkout tries the CPython download up to 6 times, 30
  seconds apart, where one failure, such as a 504 from GitHub, ended it.

## 0.8.1 - 2026-11-08

- In `smol web`, a symbol that the browser's font draws past the edges of its
  cell, as some fonts do with the ◆ before an answer, no longer leaves specks
  where it was once the conversation scrolls.

## 0.8.0 - 2026-11-08

- `smol web` shows smol in browsers as well as in its terminal, at an address
  with a token made for each run, or the same one every run with `--token`.
  Every device shares one screen, drawn on a canvas, which takes the size of
  the device used last; pictures show sharp, and what a browser copies or opens
  goes to that browser. On a phone, a row of keys adds esc, tab, ctrl, the
  arrows and paste, and a finger held still selects text. It listens on
  `127.0.0.1:8421` unless `--listen` says otherwise.
- smol ends on SIGINT as it does on SIGTERM: it puts the terminal back and saves
  the session, then exits by the signal.
- The output of a `!` command says it goes to the model with the next message,
  until that message is sent.

## 0.7.2 - 2026-11-06

- An MCP server over HTTP that rejects its credentials with a 401 now shows as
  unauthorized, in yellow, rather than as failed or still connected. A 401 on
  a call ends the connection and is reported in the conversation; the server
  isn't reconnected, since new credentials take effect in a new session.
- The memory rules ask for bare facts, so fewer memories record who asked for
  a rule, which round it came from or how it used to be.

## 0.7.1 - 2026-11-06

- A program or thread the code leaves running no longer stops when it prints
  between calls. Its output used to fill the pipe and block it until the next
  call; now what it prints in between starts the next call's output, and
  output printed while an MCP server is added is kept too.
- An error inside a function an earlier call defined names its line, as
  `an earlier call, line 2, in lookup: value = row['key']`, where it used to
  show only the calling line. Tracebacks the code prints, warnings and
  `inspect.getsource` see the source of earlier calls too.
- Errors add what led to them: `Caused by …` and `Raised while handling …` with
  their lines, notes, and up to three errors inside an exception group, such as
  the one `asyncio.TaskGroup` raises, which used to show only its count.
- Background agents an interrupt stopped are no longer announced to the model
  as `[Agent done]` in the next turn.
- On Linux a credential folder made during a session, such as `~/.config/gh`
  after `gh auth login` in another terminal, stays hidden from the code, unless
  it is inside the working directory or a folder in `[allow] write`. It was
  readable when its parent folder held nothing else hidden. New or replaced
  entries right in `~/.config`, `~/.config/git`, `~/.cargo`, `~/.local` and
  `~/.local/share` can't be read for the rest of that session.
- On Linux the sandbox is no longer dropped when a folder that holds a hidden
  path has more entries than the open file limit.
- `fetch()` keeps a list item, quote, table cell or link whose content is a
  paragraph or heading on one line with its mark, as Sphinx and MkDocs pages
  write them, and indents nested lists. The mark used to stand alone on a line.
- A `[mcp.*]` entry in `agent.toml` that can't be used, such as `type = "sse"`,
  is skipped with a notice instead of failing every session. Config errors say
  `expected a table` instead of naming types of the code, and a value of the
  wrong type is no longer quoted in them.
- A role description over several lines is listed on one line in the system
  prompt; the agent in that role still gets all of it.
- A model that sends nothing for 300 seconds fails with
  `received no data for 300s`, as `fetch()` already said, and a connection the
  system timed out gives the system's reason instead. The error of `grep()`
  past 32 MiB of matches names the path, and errors of `remember()`, `recall()`
  and `forget()` no longer repeat `memory:`.
- When Python fails to start, its output in the error has terminal escapes
  removed and is cut like other output, and an error relinking a venv's
  `python` writes the home folder as `~`.
- An agent's status shows at most 100 characters of the line it runs.
- The status of an MCP server that failed shows its last lines of stderr
  without terminal escapes or progress redraws.
- On Windows a session that was never saved no longer leaves `<id>.lock` in
  its project folder.
- smol sends a message that starts with `:` but not with a command word, such
  as `:) thanks`.
- On macOS smol's newline hint says `ctrl+j`, as Option+Return is plain Return
  in Terminal and iTerm2 by default.
- A paste of more than 1000 characters on one line is folded too.
- `@` completion offers the paths of a large tree from the top down, and walks
  the tree once per message.
- When libsmol exits unexpectedly, smol still prints how to resume the session
  if it was saved, and agents it showed at work end as failed instead of
  working on forever.
- `:resume` and `:memory` with nothing to list leave the input empty, and
  `:model ` and `:mcp ` typed with nothing to list say so.
- Photos that phones store turned, with an EXIF orientation, show upright.
- Kitty images are drawn only where `TERM` names kitty or Ghostty, or Ghostty
  sends its name over SSH, so VS Code or JetBrains started from a kitty shell
  show colored blocks instead of broken placeholders, and Ghostty over SSH draws
  sharp images.
- In Kitty and Ghostty an image goes to the terminal when it shows, at up to
  1280 pixels a side, and the terminal holds at most 24, dropping the one shown
  longest ago. At most two images load at a time, and `:new` and `:resume` free
  them.
- Web addresses in answers are links, and `<br>` breaks a line, also in a table
  cell.
- The Windows install script keeps the `%VARIABLE%` entries of the user `PATH`,
  which it used to expand for good.
- Building from a checkout whose target folder existed before the first build,
  such as a `CARGO_TARGET_DIR` made by hand, no longer fails with `target dir`.

## 0.7.0 - 2026-11-05

- The Python is inside `libsmol`: CPython 3.14 is linked in with its
  standard library, which is read from memory, so a release is only `smol`
  and `libsmol`. Opening a session no longer downloads a runtime or a worker
  module, and `libsmol setup` no longer installs them. On Windows, where
  packages' extension modules find CPython by the name `python314.dll`,
  `libsmol` keeps a hard link to itself by that name in `~/.smol`, with
  `python3.dll` beside it, and a venv's `python.exe` is a hard link too.
- Each working directory gets a folder in `~/.smol/projects` that holds its
  sessions and its venv, `.venv`, whose `python` is `libsmol` itself. A
  session resumes only in the directory it was started in; elsewhere the
  error names that directory. Sessions in `~/.smol/history` are no longer
  listed or resumed, and the new venvs start empty, so packages installed in
  the old ones need installing again. `~/.smol/history` and `~/.smol/runtime`
  aren't used any more and can be deleted.
- The worker shows as `libsmol` in process lists.
- On Windows an interrupt wakes code in `time.sleep`, waits on locks, events
  and queues, `Thread.join` and `subprocess.run`, as Ctrl-C does, and the
  session keeps its variables. Such code used to run on for 3 seconds until
  Python was restarted.
- smol is no longer published on crates.io. Install it with the install
  scripts or build it from a checkout.

## 0.6.8 - 2026-11-04

- The system prompt is reordered and shorter: the general rules follow how
  to reply, and the environment comes last, after memories and
  instructions. Skills take one line each, and the memory rules three.
- `help(Agent)` also lists its methods with their signatures.
- In Kitty and Ghostty, outside tmux, screen and zellij, the model is told
  to show the user an image by writing `![alt](path)` on a line of its own,
  so an answer can show the chart or picture it made. ACP clients that show
  such images can declare `_smol/images` in `clientCapabilities._meta`.
- `view()` now says it shows the file to the model. Its old wording led
  models to believe the user had seen the file too.

## 0.6.7 - 2026-11-03

- Copying an agent's title that wraps over several rows keeps the start of
  every row. The rows after the first lost as many columns as the agent's
  symbol and name take on the first.
- A selection is highlighted only over text, so the highlight ends where each
  row's text ends and shows exactly what gets copied.

## 0.6.6 - 2026-11-03

- `:memory` lists the memories the session sees, the project's and then the
  global ones, in a list that typing filters. `del` marks the selected one
  in red and `enter` forgets it, while any other key keeps it, so a held
  `del` can't forget several. A session's system prompt keeps what it
  listed or counted when it opened, so a forgotten memory leaves it from
  the next session. For ACP clients: `_smol/memories` lists them and
  `_smol/forget` deletes one, both answered at once, even while a turn runs.
- A highlighted choice too long for smol's popup list, such as a long memory
  or session title, scrolls through its text after a pause, starting over
  each time the highlight lands on it.
- The model gets each task as the user wrote it, without the `New task:`
  line, and attached files follow in their own tags without an
  `Attached files:` line. What smol itself writes into the conversation is
  now always in square brackets and shorter: a message sent during a turn
  starts with `[The user wrote while you were working]` instead of
  `Task update:`, background agents that end are announced as
  `[Agent done]`, and notes like `[no output]`,
  `[not run: an earlier call failed]`, `[not attached: …]` and
  `[image x.png: not shown, …]` follow one pattern.
- A prompt with neither text nor attachments is refused with `task: empty`
  instead of sending the model an empty message.

## 0.6.5 - 2026-11-02

- A paste of more than five lines that starts with `!` shows in smol's input
  box as a shell command, as a shorter one does, and backspace at its start
  turns it back into a message. It used to look like a message and then run
  as a shell command when sent.
- An error in `model.toml`, `agent.toml` or `roles.toml` names the key of a
  bad value instead of quoting the value, so an API key, header or token
  written without quotes, or as a string where a table belongs, no longer
  shows in the error or the log. rmcp's own log lines, which held the whole
  URL of an MCP server it couldn't reach, are left out of the log by default.
- An agent that `stop()` or the end of a failed turn stopped ends under its
  call as it is saved, as "stopped by stop()" or "stopped before it
  answered", instead of as interrupted by the user until the session was
  loaded again.
- An agent started in the background that ends by itself while a step is
  interrupted or fails is announced with an "Agent done:" message in the next
  turn, as one that ends between steps is.
- Output with control characters such as NUL, BEL or backspaces no longer
  breaks the lines smol draws it on: they are dropped, and a backspace moves
  back over the character before it as in a terminal.
- The agents smol pins below the conversation stay there when the window is
  resized, a call is expanded or an image loads, instead of vanishing for a
  frame.
- In Ghostty and kitty an image is sent to the terminal once, and drawing it
  at another width only places it again. Resizing the window used to send
  every image wider than the conversation again at each width.

## 0.6.4 - 2026-11-02

- smol shows an image that an answer puts on a line of its own, from a path or
  a web address, in the conversation: through Kitty's graphics protocol in
  Ghostty and kitty, and as colored half blocks in other terminals and inside
  tmux, screen or Zellij. Its alt text shows behind a spinner while it loads, and alone as
  before when it can't be shown. Clicking it opens the image in the system's
  viewer. Images the code viewed show under their call when expanded.
- `remember()` with the same text in the same scope, project or global,
  returns the id of the memory already saved instead of saving another. A
  batch of memories that failed halfway and ran again used to save its first
  ones twice.
- The system prompt asks to read large or many files in parts or to search
  them with `grep()`, next to printing only what is needed.
- The system prompt asks to put temporary files in `$TMPDIR`, which
  `tempfile` uses. Code that wrote to `/tmp` directly failed with
  `PermissionError` in about one deepseek run in ten.

## 0.6.3 - 2026-11-02

- The system prompt says that packages installed into the venv can be
  imported right away without naming `pip install`, and words the rules on
  starting agents and on memories more directly. Keeping one fact per memory
  and passing `project=False` only when the user says a fact holds in every
  project are now separate rules.
- A call that fails or doesn't run no longer starts its reply with `Error:`:
  the exception and the line that raised it, or why the call didn't run,
  follow the output after a blank line, and the system prompt no longer
  explains the marker. In a deepseek run the model recovered from errors as
  fast as with it.

## 0.6.2 - 2026-11-02

- The system prompt gives `remember()`'s 300-character limit and says that
  `recall()` returns up to 10 memories, which `help()` used to say alone, and
  it asks to search memories by the task's key words. It calls memories
  global or the project's, where it used to say for every folder or for this
  folder. The rules on when to save and forget move from Rules to a section
  of their own under Memories. Besides what the user asks for and their
  preferences and corrections, the model now saves only pitfalls and failed
  approaches in the project that no file records, instead of anything it
  worked out about the folder, which saved descriptions of code that went
  stale. A memory is global only when the user says it holds in every
  project.
- `recall()` fills what its matches leave of its 10 memories with the newest
  ones. A query in other words than a memory's, such as English words for a
  Chinese memory, used to find nothing, and the model went on as if nothing
  was saved.
- The system prompt lists `agent()` and its handle's methods with the other
  functions, gives the rules on when to start agents a section of their own
  under Sub-agents, and says that a single `print()` over 8192 characters is
  cut too.

## 0.6.1 - 2026-11-01

- The system prompt lists the optional parameters of MCP functions by name
  only and says that `help()` gives their types, which takes what tavily adds
  to the prompt from about 1800 to 1200 characters; `help()` on a server or a
  function still shows the full signatures.
- Code that replaced `sys.stdout` with its own stream on fd 1, such as
  `io.TextIOWrapper(open(sys.stdout.fileno(), "wb", 0))`, closed fd 1 once
  the next snippet put the original stream back, and the next file the code
  opened got every later print and program output, while each snippet
  waited 2 more seconds to end. The output now stays with the code.
- Output that happens to hold the bytes that mark the end of a snippet, such
  as `libsmol` printed with `cat`, no longer moves output into the next
  snippet.
- A thread the code started no longer waits forever on a call to an MCP
  function, `agent()` or a memory function that was still running when the
  snippet ended or that it made while an MCP server was being added; the call
  raises an error instead.
- An interrupt no longer kills Python and loses its variables when the code
  had already stopped but its output was still arriving.
- When Python exits while the model writes the next code, for example from a
  thread that called `os._exit`, that code is reported as not run, with what
  Python printed last, instead of as the code that ended Python.
- Editors get the code the model writes when it first appears and then at
  most every 100 ms instead of on every token. Each update carries all of the
  code, so long code used to send hundreds of megabytes and could stall every
  session.
- With `max_tokens` set in `model.toml`, compaction starts early enough to
  leave room for it, and summary requests leave room for it too. A server
  that refuses a request whose input and `max_tokens` together pass the
  context no longer fails every turn once a session grows; the larger
  `max_tokens`, the earlier compaction starts.
- On Linux the code can list `/`, the home folder and any other folder that
  holds a hidden path, where `ls`, `os.listdir` and `git status` failed with
  a permission error. Folders below that are hidden can be listed too, but
  what they hold still can't be read.
- On Linux a symbolic link in a writable folder that holds a hidden path, such
  as a link in the home folder when it is the working directory, no longer
  makes the place it leads to writable.
- `~/.config/git/credentials`, `~/.pgpass`, `~/.vault-token` and
  `~/.terraform.d/credentials.tfrc.json` are hidden from the code too.
- A client that opens a session with a relative `cwd` gets an error, as ACP
  requires an absolute one; such a session used to look for instructions,
  skills and the venv in the wrong place.
- `recall()` with a NUL in the query finds memories instead of failing with
  "unterminated string", and other control characters separate words.
- An MCP function whose tool declares no output schema returns a `str`, as
  its signature says, even when the server also sends structured content;
  it used to return a dict and drop the text, including notes on images
  that weren't kept.
- `libsmol setup` writes `model.toml` aside and renames it into place, so a
  write that fails halfway leaves the old file instead of an empty one.
- When a model error ends a turn, agents still running in the background end
  as "stopped before it answered" instead of "interrupted by the user".
- Copies of images and videos larger than their limit are no longer read,
  and the name of a missing tool the model called is cut to 64 characters,
  in the reply to the model and where it is saved and shown.
- Output and command results drop the payload of DCS, SOS, PM and APC
  sequences, such as kitty and sixel images, and an ESC right before another
  sequence no longer leaves that sequence's bytes in the text.
- An MCP server named like a function that agents `agent()` starts don't
  have, such as `agent` or `remember`, works under the same name in those
  agents, where it used to raise `NameError`.
- When output redrawn with `\r`, such as a progress bar, is so long that its
  middle is dropped, the note on the dropped characters stands where they
  were instead of in the middle of a line.
- An attached or viewed image or video is held to the limit of what it is
  rather than of its extension, so a 15 MB PNG named `.mov` is refused and a
  15 MB MP4 named `.png` is taken as a video. A file with a media extension
  that holds no image or video is held to the 1 MB limit of other files.
- Requests a client sent for a session that then fails to open, such as one
  open in another process, get answers instead of none.
- smol restores the terminal when it is killed with SIGTERM, ends a scrollbar
  drag let go over the completions, ends a frame left unfinished by an error
  before restoring the terminal, and keeps emoji and accents whole in the
  shimmer of a running agent's status.

## 0.6.0 - 2026-11-01

- `remember(text, project=True)`, `recall(query="")` and `forget(id)` keep
  memories across sessions in `~/.smol/memory.db`. A memory belongs to the
  working directory, or with `project=False` to every directory; a session's
  system prompt lists the newest of the latter when it opens and says how many
  the directory has, which `recall()` finds by whole words, Chinese ones too.
  Agents that `agent()` starts can only recall. SQLite and a Chinese
  dictionary make `libsmol` about 3 MB larger.
- A thread stuck writing to a full pipe no longer hangs the end of a snippet,
  which used to end with the worker killed and every variable lost. Pipes the
  code opened are still flushed after each snippet, on threads the snippet
  waits for only briefly.
- `help("name")` describes a function, class or module the code defined under
  a built-in's name instead of the built-in.
- `model.toml` must give `api` as an `http://` or `https://` URL, which used
  to show only when the first request failed.
- A quoted value in a `SKILL.md` front matter followed by a comment no longer
  keeps its quotes.
- Code that contains ```` ``` ```` shows as one block in smol and in editors.
- While MCP servers connect, smol no longer shows a new turn as thinking.
- An agent that `agent()` starts is told its answer goes to the agent that
  gave it the task.

## 0.5.1 - 2026-11-01

- The runtime and the worker module in `~/.smol/runtime` are no longer named
  after the machine's target, so a configuration directory serves one
  operating system and architecture; machines of different kinds that share a
  home folder each need their own `SMOL_CONFIG_DIR`. The runtime is downloaded
  again and each working directory gets a new venv, so packages installed with
  0.5.0 have to be installed again; the 0.5.0 runtime, module and venvs are
  removed a week after their last use.

## 0.5.0 - 2026-11-01

- The code runs in CPython 3.14 instead of RustPython. It is the same pinned
  build of [python-build-standalone](https://github.com/astral-sh/python-build-standalone)
  on every machine, which `libsmol setup`, or else the first session before
  it opens, downloads into `~/.smol/runtime` together with the worker module
  of the `libsmol` version, and a session can't open until that has worked
  once. Runtimes exist for Linux (x86_64 and arm64 with glibc), macOS (Apple
  silicon and Intel) and Windows (x86_64); `libsmol` built for anything else
  can't open a session. Plain Python runs several times faster, and `libsmol`
  is 7 MB instead of 33 MB.
- Each working directory has a venv in `~/.smol/runtime/venvs`, shared by its
  sessions and the agents they start, which the code can write. `pip install` puts
  packages there, C extensions such as numpy and pandas included, and the
  session can import them right away, editable installs too; `sys.executable`
  and the `python` and `pip` on `PATH` are the venv's, and in the sandbox pip
  keeps its cache in the session's temporary folder. A venv goes once its
  directory is gone and no session has used it for a week, and another
  version's runtime or module once no session has used it for a week.
- Functions and classes the code defines can't be sent to other processes,
  which can't import them, so `multiprocessing` and `ProcessPoolExecutor`
  raise an error that says to put them in a `.py` file.
- On Linux and macOS, code that waits on a lock or a queue can now be
  interrupted. A syntax error points at an unclosed bracket instead of the end
  of the line.
- The system prompt says which Python it is, that its venv is kept for the
  folder and can be written, and that installed packages import at once, and
  no longer tells the model to install a skill's packages in a venv in
  `$TMPDIR`.
- On macOS, code could read a hidden path with a folder between it and a place
  the code can write, such as `~/.config/gh` in a session opened in `~` or a
  deeper path in `[deny] read`, by renaming that folder, since Seatbelt rules
  go by path. The folders above a hidden path can no longer be renamed or
  removed.
- On macOS Python starts through `/usr/bin/sandbox-exec` again, so its
  Seatbelt profile holds before Python starts, as Landlock does on Linux,
  rather than from when the worker module loads.

## 0.4.4 - 2026-10-31

- The system prompt says that a task stays open after the answer only while an
  agent started with a name is still running. It said the task goes on after
  the answer, which read as if there were more to do.
- The system prompt names the places `[allow] write` in `agent.toml` opens to
  the code. It said that writing anywhere but the working directory and
  `$TMPDIR` fails, which was not true of them.
- The prompt for compaction asks for where the work stands when the summarized
  part ends. A summary that follows an earlier one rewrites it instead of
  merging the two, what the agent said it did is kept apart from what the
  output showed, each check names what it ran against, long content in a file
  is given by its path, and earlier tasks stay only where they still matter.
  The summary is written in the language of the tasks, and the model is told
  it covers its own work so far. In sessions that compacted often, the model
  read the same files again after every summary instead of going on.
- The system prompt says the answer goes to the user and that no hidden tests
  or graders check the work. Asked to make a project's tests pass, deepseek
  spent most steps guessing what hidden tests might check, building parts of
  the spec no test needed and often working for hundreds of steps.
- `sys.executable` in the code is the `python3` (or `python`) on `PATH`. It
  named libsmol, so code that ran a script or `-m unittest` with it got
  libsmol's usage message.

## 0.4.3 - 2026-10-30

- The system prompt says an agent `agent()` starts has the same environment as
  the one that starts it, and that a task asking for agents has each of its
  parts done by an agent once the parts are clear. In a session that asked for
  agents, the model drew every part itself first.
- Code could get libsmol, which runs outside the sandbox, to read a hidden file
  and send it to the model, by writing a fake `view()` notice to its own
  connection. libsmol now takes only a file name in the copies folder from that
  notice and reads copies only as plain files, never through a link.
- Code in the sandbox can connect only to Unix sockets in the places it can
  write, so no longer to ssh-agent, gpg-agent, Docker or D-Bus, and can't
  signal programs outside the sandbox. On Linux this needs kernel 7.1 for
  sockets with a path and 6.12 for signals and abstract sockets; older kernels
  keep the rest of the sandbox and the log says what stays open.

## 0.4.2 - 2026-10-29

- On macOS the Python process applies its Seatbelt profile itself with
  `sandbox_init` when it starts, instead of being started through
  `/usr/bin/sandbox-exec`. The profile is the same. If applying it fails, Python
  doesn't start and the session says why, rather than running unconfined.

## 0.4.1 - 2026-10-29

- The system prompt is laid out as How to reply, Running code, Functions,
  Sub-agents, Environment and Rules, with code and literal text in backticks.
  Functions are listed as Python signatures with their descriptions as comments,
  and `help()` shows the same descriptions. Sub-agents has a table of when to
  call `agent()` and says that a single task that fails raises `RuntimeError`.
- The prompt for compaction explains every label in the conversation it
  summarizes, not just four of them.

## 0.4.0 - 2026-10-29

Sessions are saved in format 8, so sessions from 0.3.1 and earlier are no longer
listed.

- `agent(task)` gives a task to a new agent, with its own Python session and the
  same files, functions, skills, instructions and MCP servers, and returns its
  answer. A list of tasks runs up to 8 agents at a time and returns the answers in
  order, with a `RuntimeError` in place of a task that failed. Each agent shows as
  its own call, its tokens are counted apart from the session's, and everything it
  did is saved with the session. Agents it starts can't start agents themselves.
- smol groups those agents under the call that started them. One at work shows
  the last lines of what it writes or prints and what it is doing, in a color of
  its own; one that ended takes a single line, and ctrl+o shows the start of its
  answer.
- Roles in `~/.smol/roles.toml`, and in `.smol/roles.toml` down to the working
  directory, each give `agent(task, role="name")` an agent with a description
  and optionally a model of its own; a list of tasks takes one role or a list
  with one per task. The system prompt lists them, and smol shows an agent's
  role in front of its task.
- `agent(task, name="...")` starts the agent in the background and returns an
  `Agent` handle at once, so the model can answer while it works; a list of
  tasks takes one name per task. `Agent.get(name)` finds it again, also after
  Python restarts, and the handle's `wait(timeout)`, `status()` and `stop()`
  return its answer, say what it is doing and stop it. The turn stays open until
  every background agent has ended. When one ends before code took its answer,
  the model gets an "Agent done:" message, and what you type meanwhile reaches
  it as a task update. While the rows of a call's running agents are scrolled
  out of view, smol pins them below the conversation.
- Only the latest 8 to 15 images and videos go with each request, and older
  ones are replaced by a note. A session that had viewed 47 images failed with
  HTTP 413 because the request grew too large.
- The system prompt is arranged in short sections and lists. A task update now
  adds to or changes the current task, and the model is told that text in a
  reply that runs code is shown to you. `view()` is described by the media the
  current model takes.
- For ACP clients: agents arrive as tool calls marked `_smol/agent`, with the
  call that started them in `parent` and their task, role and name in
  `rawInput`. A client that declared `_smol/queued` sends `_smol/enqueued` when
  it queues a message during a turn, which reaches a turn waiting on background
  agents.

## 0.3.1 - 2026-10-27

- Packages a skill's scripts need now go in a venv in the session's temporary
  folder. The system prompt used to say to make it in the skill's folder, which the
  sandbox keeps read-only outside the working directory, so creating it failed.
- The system prompt is shorter: the rules about fixing failed calls and assuming
  UTF-8 and the list repeating what the built-in functions do are gone.

## 0.3.0 - 2026-10-26

Sessions are saved in format 7, so sessions from 0.2.0 and earlier are no longer
listed.

- `:goal` is gone, along with its checker, its status and `:goal resume` and
  `:goal clear`. The `_smol/goal` notification and the `_smol/clear_goal` method are
  removed, and a `_smol/goal` flag on a prompt is ignored.

## 0.2.0 - 2026-10-26

- Python and the programs it starts run in a sandbox. On Linux (with Landlock) and
  macOS (with `sandbox-exec`) they can write only in the working directory and a
  temporary folder of their own, and can't read common credential locations such as
  `~/.ssh` or the smol configuration. On every platform they get only a few of your
  environment variables. `[allow]` and `[deny]` in `agent.toml` widen or narrow it;
  see Sandbox in the README.

## 0.1.1 - 2026-10-24

- When `model.toml` is missing, `smol` runs `libsmol setup`, which asks for an
  OpenAI-compatible endpoint, its key and a model picked from the endpoint's list,
  with the context window filled in when the list reports it, and writes the file.
  Other ACP clients that support terminal authentication offer it too.
- `smol --version` and `libsmol --version`.
- Each code call is titled with its code, so Zed shows the Python under "Run Command"
  instead of `eval`.
- Code added in Zed with "Add to Agent Thread" reaches the model as selected, with its
  file and lines marked, instead of as the whole file. libsmol now takes context
  embedded in prompts, so Zed's other `@` mentions work too, and a linked file with a
  line range is attached as just those lines.
- A session that can't open because of `model.toml` or `agent.toml` is now logged
  like other failures to open.

## 0.1.0 - 2026-10-24

The first public release: the `smol` terminal UI and the `libsmol` ACP agent.
Sessions are saved in format 6.

- The model works through a single `eval` tool that runs Python (RustPython, built
  in) in a session that keeps its variables, functions and imports, with `ls`,
  `grep`, `edit`, `fetch`, `view` and `help` ready to use.
- Interrupting stops code in place and keeps the session's variables. Code that
  can't be interrupted gets 3 seconds before Python restarts, and the model is told.
- Any OpenAI-compatible chat completions endpoint, configured in `model.toml`, with
  an output limit, reasoning effort, image and video input, and compaction of older
  steps before the context window fills.
- MCP servers over stdio and streamable HTTP, configured in `agent.toml`, show up
  as Python objects and can be turned on and off with `:mcp`.
- `:goal` keeps working until a checker agrees the goal is met, or stops with what
  only the user can provide.
- `!` runs a shell command in the session directory, text typed during a turn
  reaches the model as a task update, and sessions can be resumed.
- `AGENTS.md` (or `CLAUDE.md`) instructions and skills are read from the
  configuration directory and from each directory down to the working directory.
- `libsmol` speaks standard ACP, so Zed and other ACP clients can drive it.
- A daily log in `~/.smol/logs`, filtered with `SMOL_LOG`.
- Release archives for Linux, macOS and Windows, with install scripts that
  download and verify them.
- Packages on crates.io: `libsmol` (the agent), `libsmol-tui` (the `smol`
  terminal UI) and `libsmol-reaper` (the process groups both use).
