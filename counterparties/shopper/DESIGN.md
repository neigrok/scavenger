# Shopper: one loop, built like Claude Code

A design for rebuilding the shopper, its direction agreed on 20 Dec 2026, to be built in the phases of §15. What runs
today is in [README.md](README.md). Each part of this moves there as it is built, and the errand machinery leaves with
the last phase.

---

## 1. Why

On 20 Dec the owner asked two unrelated things a minute apart: a cheap family car for daily driving in Dubai, under
80k AED and easy to resell within a year; and, out of curiosity, what a BYD Han costs. The second became an errand of
its own, with the first one's needs copied in: "within 80k AED", "resells easily within a year", "fits the family".
Dubizzle brought 46 BYDs of other models, none a Han, and the answer was "none would do of 36". The price was never
said. Asked why, the agent judged the Han against the car's budget.

No line of code was wrong. The shape was:

- **One real tool.** The agent could only start an errand, and an errand always runs the same pipeline: research,
  search, sift, compare, picks. A price question had nowhere else to go.
- **Nothing kept topics apart.** Whatever was in the chat was in reach of every errand, so the car's needs went into the
  price question.
- **Every fix made it more special.** Checks, then needs, scores and research rounds were each added to the pipeline,
  never as a way around it.

Claude Code does far more varied work without these problems, because it is built the other way round. The model
decides each next step; the harness gives it a few general tools and a handful of mechanisms around them. This is that
harness, for the shopper. What the old DESIGN.md still planned (a report on the very models a sift leaves, more to
read) becomes a task's own choice: it asks around about the models it shortlisted.

## 2. From Claude Code to the shopper

| Mechanism | In Claude Code | Here |
|---|---|---|
| **The loop** | the model calls tools until it is done; no order of steps in code | one loop for every agent; the errand pipeline goes |
| **General tools** | Read, Edit, Bash, WebSearch: text in, text out, a failure is text | web search and fetch, the listings, the market, what owners say, showing things, reacting |
| **Sub-agents** | a fresh agent with only the brief its parent wrote; only its report comes back | a **task**: one per thing to buy, with its own transcript and a brief the chat agent wrote |
| **Background tasks** | a slow command runs on its own; its end wakes the model | a search at the broker runs on its own; when it is over the task is woken, and when the task reports, the chat agent is |
| **SendMessage** | the parent goes on with a sub-agent that keeps its context | `tell_task`: a change or a question goes to the task that read it all |
| **Memory** | a fact per file, an index loaded at the start | facts about the person, noted on purpose, given at the start of each chapter |
| **Skills** | instructions loaded by name when the work calls for them | what a buyer needs to know of a field, read when it applies |
| **Hooks** | rules the harness enforces whatever the model says | picks judged on every need, a score the domain works out, sources the task really read, plain words |
| **Todo list** | the plan, visible as it works | a task's plan, drawn in its live message |
| **The transcript** | append-only, resumed exactly | append-only per session, sent back exactly, in chapters (§4.4) |

## 3. Words

- **Session**: one agent's transcript and what waits for it. Each person has one chat session; each task has its own.
- **Chat agent**: the one a person talks to, and the only one who talks to them.
- **Task**: one thing to find out or to buy, worked in the background by an agent of its own until it reports. What ends
  in one purchase is one task. It takes the place of the errand.
- **Brief**: what the chat agent tells a task when it starts it: what is wanted and all that bears on it, nothing else.
- **Turn**: one run of an agent's loop, from what woke it to its last words.
- **Notice**: what wakes a session, or waits for its next turn: a person's message, a button pressed, a search over, a
  task's report, words from the chat agent.
- **Chapter**: the part of a session's transcript sent to the model, as it was kept. A new one starts with a recap when
  the agent's model, instructions or tools change, or when the chapter has grown too long.
- **Search**: one order at the broker, placed by a task: for listings, for a market, or for what owners and testers say.
  It is over by today's rules ([README](README.md) §3.1).
- **Listing**: one thing on offer that a task's searches found, numbered within the task. It takes the place of the
  candidate.
- **Report**: what a task tells the chat agent: words, or picks.
- **Picks**: five listings at most, best first, each judged on every need and scored out of 100, as today
  ([README](README.md) §4).
- **Fact**: one thing the chat agent noted about its person, as "a family with a small child".
- **Skill**: a page of what a buyer needs to know of a field, which an agent reads by name.
- **Stop check**: a rule the harness checks when an agent ends its turn. One that is broken sends the agent back to work,
  told why.

## 4. The loop

### 4.1 A turn

1. **Claim.** A session that has a waking notice and no turn under way is claimed through an action:
   `session.claim()`, with its version compared.
2. **Notices.** They are appended as the turn's first message, followed by how things stand now (§4.3).
3. **Work.** The model replies and its tool calls are answered. Each reply and each set of answers is kept the moment
   it exists.
4. **Stop checks.** When the model ends with words, the checks of §7 run. A broken one sends it back to work once.
5. **Outcome.** For a chat session, the last words are an answer to send. For a task, they are a note to itself, kept
   in its transcript.
6. **Release.** Notices that came during the turn leave the session due again.

One turn at a time for each session, any number of sessions side by side. Chat sessions turn in a loop of their own for
each person, as answers do today. Tasks turn in a pool of workers, and when workers are short, the person with the
fewest tasks under way goes first. Notices that arrive within 2 s of each other are taken in one turn.

### 4.2 Kept as it goes

- Each step of a turn is written in one transaction that compares the session's version. A turn whose claim was taken
  over fails at its next write and stops.
- After a restart, a tool call without an answer is answered "Not known whether this ran: the shopper restarted. Check
  before doing it again.", and the turn goes on.
- What a tool would do twice it does once. A task's id and a search's order id are made from the tool call that asked
  for them, so the database or the broker refuses the second. Only a Telegram message can still go out twice, as today.

### 4.3 What a turn is given

- **The chapter**, exactly as it was kept.
- **The notices**, in words, as one user message. Each says what it is: "(Not from John: the search for "Toyota
  Corolla 2020–2022" is over: 46 listings, 41 from Dubizzle and 5 from CarSwitch.)"
- **How things stand now**, as a system message that clears at the next user message (`clear_at`): the time in Dubai,
  and for the chat agent its person's open tasks, a line each. A task that ended is not there: it is one `list_tasks`
  away, and the chat agent never brings up an old wish.

**Whose words go where.** What a stranger wrote reaches a model only as a tool's result: a seller, a web page, a forum,
and a task's report, which quotes them. When the harness brings such text unasked, as the report that woke the chat
agent, it writes the call to `read_task` itself, with its result, so the text reads as something read, not something
said. The person's words are a user message. The harness's own words are a user message marked as not theirs, or a
system message.

### 4.4 Append-only, in chapters

On models with preserved thinking, earlier thinking stays valid only while everything before it goes back exactly as it
was: the same model, instructions and tools, and every earlier message unchanged. So nothing kept is ever edited.

A chapter ends when:

- **its edition is no longer the running one.** Each chapter keeps the digest of its model, instructions and tools. A
  release that changes them starts a new chapter in each session at its next turn.
- **it has grown past a size**, 100K tokens to start.

A new chapter opens with a recap the harness writes from the store, as one user message:

- **chat agent:** the facts it noted, the person's open tasks, and the chat's last 40 messages in words.
- **task:** its brief, what it reported so far, what its searches hold, and what it was told since.

Old chapters stay in the store, for a person looking into what happened.

### 4.5 Limits

- **A chat turn:** 120 s and 20 tool calls. Past either, the person is asked to write again, as today.
- **A task:** a budget of tool calls, 150 to start, and an hour to its first report. Near either end it is told to report
  what it has. At the end it is stopped, and its last words are reported for it.
- **A model that fails:** its client tries again. A task whose turn fails three times has failed, and the chat agent
  hears of it as a notice.

## 5. The chat agent

Its instructions are short and general:

- **who it is:** a friend who knows how to buy, mostly in Dubai;
- **how it talks:** plain words and reactions;
- **topics:** how it keeps them apart, when it answers itself, and when it gives a task;
- **sources:** prices and what people say come only from what it read, with where and when.

| Tool | Does |
|---|---|
| `web_search`, `web_fetch` | the API's own: a fact, a spec, a dealer's price, a page the person sent |
| `start_task` | a title and a brief: the task starts, and its live message appears as a reply to the message that asked |
| `tell_task` | words to a task: a change ("only 2015 and newer") or a question about what it read; the answer comes back as a report |
| `stop_task` | everything the task has open is dropped |
| `watch_task` | a task that reported goes on looking for so many days, or stops |
| `list_tasks` | the person's tasks, the ended ones too when asked |
| `read_task` | what a task reported, its plan, and its searches |
| `read_listing` | one listing whole, as its seller wrote it |
| `show_picks`, `show_listings` | a task's picks, or a few listings, each as a message of its own after the words |
| `react` | a reaction on the person's newest message |
| `remember`, `forget` | a fact about the person |
| `read_skill` | a skill's page |

**How it keeps topics apart:**

- **A question gets an answer.** When one look on the web answers it ("how much is a BYD Han", "is the Yoyo 3 safe"),
  it answers in the same turn, with links, and with where and when a price was seen.
- **A purchase gets a task.** What takes the listings, the market or comparing several things is a task, one for each
  thing the person would buy.
- **A brief carries only its own topic.** What the chat agent knows of the person goes into a brief only where it
  matters there: the family matters to the car, not to the price of a Han.
- **Lasting facts are noted.** What it learns of the person that will matter again, it notes as a fact. What matters to
  one task stays in that task's brief.
- **Changes go to their task.** A change to what a task looks for is told to that task; a new thing to buy is a new
  task. An answered question stays answered: tying it to another task is the person's call.

**The two messages of §1, again:**

- **The car.** It notes the family and the city as facts, starts "A family car under 80k AED" with a brief of all they
  said, and says in a line what it assumed. The task's live message appears under their message.
- **The BYD Han.** It searches the web and answers in 10 to 25 s: new from the dealer at so much, as the dealer's site
  says today, and used ones on Dubizzle from so much, with links. It asks whether to look at the used ones. Nothing of
  the car's budget is in it, as nothing calls for it.
- **The car's picks.** Minutes later the car task reports. The chat agent is woken, says in two lines what stands out,
  and the five picks follow, each with its score.

## 6. Tasks

### 6.1 How one goes

A task is **working** (a turn under way or due), **waiting** (searches open), **reported**, **watching** until a day,
**stopped** or **failed**.

1. **Started** by the chat agent with a brief, which is its first notice.
2. **It plans.** Its live message shows the plan as it goes, with each search's sources ticking, as today.
3. **It searches and waits.** It places searches and ends its turn. It is woken as each is over, reads what came, and
   searches again or reports.
4. **It reports.** A report wakes the chat agent. A task that reported is done, unless it is told more or watched.
5. **Told more**, it is woken with those words and goes on from where it was, with all it read.

| Tool | Does |
|---|---|
| `web_search`, `web_fetch` | the API's own |
| `search_listings` | a name, terms as an order's content, and a segment where such things are sold by many: the counterparties are asked, and it is woken when the search is over |
| `read_listings` | a search's listings a line each, a page at a time: number, title, price, where, first words, the person's ✅ or ❌ |
| `read_listing` | one listing whole |
| `read_market` | a segment's market: now, if a counterparty told it within a week; otherwise it is asked for, and the task is woken when it is told |
| `ask_around` | a report order: what owners, testers and authorities say, on the web, Reddit, YouTube and the Telegram chats; it is woken when the reports are in |
| `plan` | its steps, shown in its live message |
| `report` | words to the chat agent: an answer, a question only the person can answer, or what was found and why nothing would do |
| `report_picks` | the picks, held to the rules of §7 |
| `read_skill` | a skill's page |

Its instructions say how to work, not what to know. It looks wide before narrowing, judges every listing on the needs
the brief implies, reads what the cheapest say of themselves, and never says of a thing what its text doesn't. It
reports what would change the choice and nothing more, and asks, in a report, rather than guess when the brief can't
tell.

### 6.2 Waiting and waking

A task that ends its turn with searches open waits. A search is over by today's rules:

- every source is done;
- 40 s after the last order, if something was found;
- 3 minutes after it, if nothing was;
- for a market, 90 s.

The listener that follows the broker's log turns each search that is over into a notice for its task.

### 6.3 Watching

At the broker it is as today: a task's listing searches are orders left open until the day. A thing found that the task
didn't know is news. The first news wakes the task 5 minutes on, so what one look brings is read together. The task
reads the news beside its picks, and reports picks again only when something beats one of them. Most rounds end in a
line in its transcript and nothing told.

### 6.4 Stopping

A stop, by the chat agent or by the button, does three things. It cancels the task's open orders, tried again until
the broker confirms. It ends any turn under way at its next step. And it draws the live message as stopped.

## 7. Rules held in code

Instructions are what an agent is asked to do. These are what it can't get past.

- **Picks.** `report_picks` takes these rules:
  - each pick is a listing of this task's searches;
  - each pick is judged on every need the report names: yes, partly, no or unknown, with why and the address it rests
    on, and a need left out is unknown;
  - the domain works out the score;
  - a listing that fails a need of safety is never a pick: it becomes the nearest miss, with that need as why;
  - the rest go best first by score, five at most.

  This is `needs.rs` and `picks.rs`, as today.
- **Sources.** An address given for a verdict or a warning is one the task read: in a web search's results, a page it
  fetched, a report's claims or a listing. One it didn't read is refused, named. A warning without an address is
  refused.
- **Plain words.** The chat agent's last words with Markdown in them (bold, headings, lists, tables) break a stop check,
  and it writes them again.
- **Nothing left hanging.** A task that ends a turn with nothing open and nothing reported is sent back to report what
  it has or to look further. The second time, its last words are reported for it.
- **Who may do what** is in the toolsets: only the chat agent talks to the person, and only tasks place orders.

Each refusal is worded from the values that caused it: "The Camry 2019 (listing 14) has no verdict on 'airbags for the
rear seats'".

## 8. Memory

`facts`: a person's, a line each, with when it was noted, until it is forgotten. The chat agent notes them with
`remember`, from what the person said, and forgets one when the person says otherwise. They are in each chapter's
recap, and every `remember` and `forget` since is in the chapter itself. Tasks don't see them: what bears on a task is
in its brief.

## 9. Skills

`counterparties/shopper/skills/` holds a page each, its first line a description. Both agents are given the list, a
line each, and read a page with `read_skill` when it applies. To start:

| Skill | What it holds |
|---|---|
| `cars-in-the-uae` | GCC spec; accident and flood history; airbags, front and rear; Euro NCAP and IIHS results; heat and the AC; steadiness at 140 km/h; resale; where cars are sold here |
| `choosing-what-to-buy` | the research method of today's researcher: a wide first look at six to eight contenders; the needs of safety asked of the maker's spec sheet and the tests; each contender judged on every need before narrowing |
| `judging-a-listing` | what a seller's text says and what it leaves out; signs of a fake or a rebuilt car; a price against like ones |
| `things-for-babies` | the standards for car seats, strollers and pacifiers; recalls; what parents complain of |
| `prices` | a price from a market, from a listing or from a dealer's page, and how each is said: where and when it was seen |

Knowledge of a field lives on its page, not in the instructions. A new field is a new page.

## 10. What the person sees

| When | What |
|---|---|
| at once | 👀 on their message |
| while the chat agent works | "typing…" |
| 3 to 25 s | its answer; to a question, the answer with links |
| with a task | its live message, as a reply to their message: the plan ticking off, its sources, and **Stop** |
| when a task reports | a few lines from the chat agent, then each pick as a message of its own, as today: photo, price against like ones, "Meets your needs: 84/100", a line per need, for and against, **Open**, ✅ and ❌; then **🔔 Watch for new ones** |
| while watched | the live line counts what was looked at; what beats a pick comes as a new message, silent at night |

## 11. What stays, what goes

| Stays | As |
|---|---|
| people and access, the owner's **Let in** and **Turn away** | as today |
| messages and answers, sent until delivered | an answer also carries what it shows after its words |
| listing, market and report orders, the log, sources, "the search is over" | `search.rs`, `follow_log` |
| markets kept a week | `market.rs` |
| needs, verdicts, the score, safety out, five at most | `needs.rs`, `picks.rs` |
| live messages, pages, ✅ ❌ **Stop** 🔔 | `chat/` |
| watching: orders left open, news | §6.3 |

| Goes | In its place |
|---|---|
| the errand and its goal (wants, inquiries, brief), its facts, steps and workers | tasks and the loop |
| sift and compare (`models/`) | the task reads and judges itself |
| research orders and the researcher counterparty | a task with the `choosing-what-to-buy` skill (§16, decision 3) |
| the progress page by stages | the task's plan |
| the briefing rebuilt every turn | the chapter |

**Data**, in its own SQLite file as today:

| Table | Holds |
|---|---|
| `sessions` | a person's chat or a task: its chapter, edition, state and version |
| `entries` | a session's transcript: chapter, number, role, and the blocks as the API had them; appended only, by key |
| `notices` | what waits for a session, whether it wakes it, and the turn that took it |
| `tasks` | title, brief, state, plan, watch, the message that asked, version |
| `searches` | a task's orders: what was sought, its sources, when placed, when over |
| `listings` | a task's things found, numbered within the task, with the person's mark |
| `reports` | a task's reports, words or picks |
| `facts` | each person's |
| kept as they are | `people`, `messages`, `answers`, `live_messages`, `showings`, `markets`, `cursor` |

One migration makes these and drops the errands' tables.

## 12. Layout

```
counterparties/shopper/
  domain/    people, messages, answers; sessions, notices, entries; tasks and their plans; searches, sources,
             listings, markets, reports; needs, picks and the score; facts; addresses read: pure
  actions/   one file per action
             messages/  hear
             sessions/  take_turn, release_sessions
             tasks/     start_task, tell_task, stop_task, watch_task, report, report_picks
             searches/  place_search, close_searches, wake_searches
             memory/    remember, forget
             log/       follow_log
             answers/   send_answers
             buttons/   press_button
             live/      paint_tasks
             people/    judge_access, let_in_listed
  agent/     chat.md and task.md, their instructions; chat_tools and task_tools; wire, the tools' inputs; text, how
             things read in words; recap, a chapter's first message; stop_checks
  skills/    a page each
  store/     SQLite: a repository per table, and the batch that commits them together
  chat/      Telegram: what it hears, live messages, picks as messages
  app/       config, wiring, and the loops: listen, a chat turn loop per person, the task pool, follow the log, wake,
             paint, close searches
```

## 13. `libs/llm`

- **Kept as it goes.** `Talk::turn` hands each reply and each set of answers to a `Journal` as it is made.
- **`pause_turn`.** A reply paused by a server tool continues the turn instead of failing it.
- **Server tools.** The API's `web_search_20260318` and `web_fetch_20260318` sit beside a toolbox's own tools. Their
  blocks go back as they came, and the addresses in them are read out for the rule on sources.
- **Turn-scoped system messages**, cleared at the next user message (beta `mid-conversation-system-clear-at-2026-08-21`).
- **Written calls.** The harness can append a tool call it wrote itself, with its answer.
- **Per agent.** Model and effort for each agent come from `shopper.toml`.

## 14. Shapes considered

| Dirty | Clean, chosen |
|---|---|
| patch the errand prompt so that price questions don't become errands | general tools, so they never need to |
| one agent, everything in one transcript | a chat agent, and tasks with their own: forty listings fill the task's context, not the chat's |
| tasks as tokio tasks in memory | sessions in SQLite, claimed through an action: a restart loses nothing, and the tables say where everything stands |
| keep a turn when it ends | keep each step as it is made: a turn cut off goes on, and no paid reply is asked for twice |
| a task writes to the person itself | it reports to the chat agent, so the person hears one voice, which knows all that was said |
| rules in the instructions | rules in the tools and the stop checks (§7) |
| the whole chat as memory | facts noted on purpose, and briefs that carry only their own topic |
| rebuild the conversation every turn, as today | append-only chapters: preserved thinking stays valid, and the cache holds |
| a general harness in `libs/` now | the harness in the shopper, the loop in `libs/llm`; the rest moves to `libs/` when a second bot wants it |
| a switch between errands and the loop inside one binary | the loop built in place; the running container stays on its image until the cutover |

## 15. Building it

In place on main. The running shopper stays on the image it has. The new one runs beside it as `shopper-next`, on a
second bot with a database of its own, until the owner prefers it. Then it takes @scavenger_ai's token, and the errand
code is deleted. Each phase is of use by itself: tested, clippy-clean, committed, and deployed on the second bot.

1. **One loop.** `libs/llm` (§13); sessions, entries, notices and chapters; the chat agent with web search and fetch,
   reactions, memory and skills. Questions are answered, with sources.
2. **Tasks.** Start, tell, stop, list and read; the plan and the live message; searches for listings, markets and
   reports, and the notices that wake; reports in words.
3. **Picks.** `report_picks` and its rules; `show_picks` and `show_listings`; ✅ and ❌; answers as replies to what asked.
   Cost and speed are measured here, before the cutover: a question should take 10 to 25 s, and a car 3 to 8 minutes.
4. **Skills.** The pages of §9.
5. **Watching.**
6. **The cutover.** The token moves and the migration runs; the errands, steps, models, research and its counterparty
   are deleted; the README is rewritten from this, and this page is emptied.

## 16. For the owner to decide

1. **Models.** The agent has run on Sonnet 5.5, as agreed before. Opus 5.5 for both agents is proposed now: the
   judgement that failed on 20 Dec was the agent's, and a task judges for minutes on end. Sonnet 5.5 costs half.
2. **The second bot.** Proposed. It needs a token from @BotFather in `shopper-next.toml`. Without it, the new shopper
   goes straight onto @scavenger_ai after phase 3.
3. **The researcher counterparty.** Retiring it is proposed: a task researches with `choosing-what-to-buy`. It could
   instead stay, as a tool of tasks.
