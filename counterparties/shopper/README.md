# Shopper

A Telegram bot for a few people: one chat agent answers questions and starts background tasks for things to buy or find
out. The chat agent talks to the person; each task has its own transcript and brief, searches listings, markets and the
open web, waits for results, and reports back to the chat agent. Picks are judged on the brief's needs and scored by the
domain, and a task can be watched for new listings on a schedule.

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client `shopper`.
It places orders and never takes them, so it never registers.

```
 person ◄──► chat agent ── start / tell / stop / read / watch ──► task ──► searches at the broker
                 ▲                                                 │
                 │◄──────────── report / picks ────────────────────┘
                 │
          sessions · chapters · facts · tools
```

## How it works

- **One loop.** Each session is one agent's transcript and notices. A turn claims the session, appends notices and how
  things stand, runs the model and tools, checks stop rules, and releases. Replies and tool answers are journaled as
  they are made; a turn cut off by a restart or by its time answers its open tool calls as not known to have run, instead
  of running them twice, so a transcript is always one the API takes. A turn that fails at a write because another
  process changed the session stops.
- **What makes a task due** is one rule: its session has an unread notice that wakes it, or was left in the middle of a
  turn, and the task was not stopped or given up. What comes while a turn runs is read in the next one. Once a task has
  reported, only what it is told wakes it: what its late searches bring does not.
- **Chat sessions** belong to a person. They answer questions from the web, remember facts about the person, start and
  manage tasks, react, and show picks or listings. An answer goes out as a reaction, then its words, then each listing it
  shows, and what went out is kept as it goes. Their instructions stay short and general.
- **Tasks** are started by the chat agent with a title and brief, and run in a worker pool, the person with the fewest
  open tasks first. Each has a plan shown in a live Telegram message, places searches and waits to be woken. A task
  that reports is done unless told more or watched.
- **Searches** are listing searches, market orders and report orders. The log listener updates their sources and
  listings; searches close when every source is done, 40 s after the last order when something was found, 3 min after it
  when nothing was, or 90 s for a market. Closing a search wakes its task with a notice. A stopped or reported task's
  open orders are canceled, retried until the broker confirms.
- **Watching** turns each of a task's listing searches into a broker schedule: it looks now and again every cadence
  (hourly, every 6 or 12 hours, or daily) for 30 days by default, 1 to 90 when asked. A watch can be set on a reported
  task or one just started. New listings from a scheduled run wake the task after five minutes, so one look is read
  together; it reads them beside its picks and reports again only when something beats one. Stopping, expiring or
  failing a task ends its schedules and cancels their open runs.
- **Chapters** are append-only transcripts. A new chapter starts, with a recap from the store, when the model,
  instructions or tools change, when a chapter passes 100K tokens, or when a chapter was left in a state the API refuses. Turn-scoped system messages use the API's
  `clear_at` beta; server web search and fetch blocks are kept byte for byte.

## Rules held in code

- **Picks.** `report_picks` accepts at most five listings of the task, each judged on every need the brief names; a need
  left out is unknown. The domain computes the score and refuses a pick that fails a safety need, making it the nearest
  miss. A source address must be one the task read: a web search result, a fetched page, a report claim, or a listing.
  A warning without an address is refused.
- **Plain words.** Markdown in the chat agent's last words breaks a stop check and it rewrites them once.
- **Nothing left hanging.** A task that ends a turn with nothing open and nothing reported is sent back once; if it
  fails again, its last words are reported for it.
- **Limits.** A chat turn has 120 s and 20 tool calls. A task has 150 tool calls and an hour to each report, counted from
  when it was asked or told more; it is told when either is nearly over, and after it only `plan` and the reports run. A
  watching task owes no report, and has 150 calls a turn. One turn of a task has an hour and 60 tool calls. A task
  failing three turns in a row is marked failed and its person's chat hears of it.
- **Who may do what.** Only the chat agent talks to the person and manages tasks; only tasks place searches.

## Words

- **Session**: one agent's transcript and notices: a person's chat or a task.
- **Notice**: what wakes a session or waits for its next turn.
- **Chapter**: a part of a transcript sent to the model; recap starts the next chapter.
- **Task**: one thing to find out or buy, worked by its own agent.
- **Brief**: what the chat agent tells a task when it starts it: what is wanted and all that bears on it, nothing else.
- **Search**: one order at the broker: listings, a market, or a report on what owners and testers say.
- **Listing**: one thing on offer a task found, numbered within the task.
- **Report**: what a task tells the chat agent: words or picks.
- **Fact**: one thing the chat agent noted about its person.
- **Skill**: a page of buyer's knowledge in `skills/`, read by name with `read_skill`.

## Tool surface

**Chat agent:** `web_search`, `web_fetch`, `start_task`, `tell_task`, `stop_task`, `watch_task`, `list_tasks`,
`read_task`, `show_picks`, `show_listings`, `react`, `remember`, `forget`, `read_skill`.

**Task agent:** `web_search`, `web_fetch`, `search_listings`, `read_listings`, `read_listing`, `read_market`,
`ask_around`, `read_reports`, `plan`, `report`, `report_picks`, `read_skill`.

## Data

Its own SQLite file, `data/shopper.db`:

| Table | Holds |
|---|---|
| `sessions` | a chat or task session: chapter, edition, state, version |
| `entries` | a session's transcript, append-only by number, blocks as the API had them |
| `notices` | what waits for a session, whether it wakes it, and the turn that took it |
| `tasks` | title, brief, state, plan, watch, the message that asked, tries, when its report is due, version |
| `searches` | a task's orders: what was sought, sources, when placed, when over, the watch it belongs to |
| `watch_schedules` | a watched listing search: its cadence, broker schedule state and current run |
| `listings` | a task's things found, numbered within the task, with the person's mark |
| `reports` | a task's reports, words or picks as JSON |
| `facts` | each person's noted facts |
| `answers` | what a person is told: words, a reaction, listings still to show, and whether it went out |
| `people`, `messages`, `live_messages`, `showings`, `markets`, `cursor` | access and Telegram delivery, live task messages, shown listings, kept markets, broker log position |

Findings and files are read from the broker, never copied. A fresh database starts with these tables; the errands'
tables were dropped.

## Running it

`shopper.toml`, next to its example, git-ignored:

| Key | Holds |
|---|---|
| `bot_token` | its own bot's token from @BotFather |
| `llm_key` | the model key |
| `[chat]` / `[task]` | optional `model` and `effort`; defaults are Opus 5.5 at low effort for chat and medium for tasks |
| `broker` · `clients` · `client` | the broker, clients file and the shopper's client entry |
| `database` | its SQLite file; `SHOPPER_DATABASE` overrides it |
| `[[person]]` | `name`, `telegram`: let in at every start; anyone else who writes waits for the owner's answer in the maintenance bot, and each start asks again about whoever still waits |
| `maintenance` | maintenance operator URL; `MAINTENANCE_URL` overrides it |

`skills/` sits beside the config and holds one Markdown page per skill; its first line is the description. Docker copies
it to `/etc/shopper/skills`.

Each agent runs every turn through `libs/llm` with a journal and server web tools. The app runs the listener, per-person
chat loops, the task worker pool, log follower, search closing, cancellation, watch schedules/wakes/ends and live-message painter.

## Layout

```
counterparties/shopper/
  domain/    messages, answers, people; sessions, entries, notices; tasks and plans; searches, sources,
             listings, markets, reports; needs, picks and score; facts; pure
  actions/   one file per action: messages/hear; sessions/take_turn, chapter and journal; tasks/*; searches/*; watches/*; memory/*;
             log/follow_tasks; answers/send_answers; buttons/press_button; live/paint_tasks; people/*
  agent/     chat.md and task.md; session_talk, chat_agent, task_agent; chat_tools, task_tools, budget; wire; text; recap; stop_checks; skills
  skills/    one page per skill  (cars-in-the-uae, choosing-what-to-buy, judging-a-listing,
             things-for-babies, prices)
  store/     SQLite repositories, the batch that commits them together, and migrations
  chat/      Telegram: inbox, pages, picks and listings messages
  app/       config, wiring, and the loops: listen, chat turns, task pool, log follow, close/cancel, paint
```

It shares, with the other bots: `libs/counterparty` (orders, log, findings), `libs/llm` (conversation, journal,
server tools, web search), `libs/operator`, `libs/telegram-bot`.

## Left out

- A router or Telegram topics: the chat agent keeps topics apart.
- Groups, voice, photos to models; a pick is sold or a price changes notice for shops with no price in titles.
- Rebuilding old errand data: cutover started on a fresh database.
