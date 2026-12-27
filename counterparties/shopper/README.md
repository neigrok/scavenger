# Shopper

A Telegram bot for a few people: one chat agent answers questions and starts background tasks for things to buy or find
out. The chat agent talks to the person; each task has its own transcript and brief, searches listings and the open web,
waits for results, and reports back to the chat agent. A task that buys queries
every offer found, reads the best ads whole and advises one. A task can be watched for a better offer on a schedule.
It talks to Telegram through [the coordinator](../../coordinator/README.md).

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client `shopper`.
It places orders and never takes them, so it never registers.

```
 person ◄──► chat agent ── start / tell / stop / read / watch ──► task ──► searches at the broker
                 ▲                                                 │
                 │◄──────────── report / advice ───────────────────┘
                 │
          sessions · chapters · facts · tools
```

## How a purchase is chosen

One agent holds the whole purchase in its head, and code only gives it the means. A ranking by written criteria was tried
beside it on the same requests: it led with the same car, offered a few more beside it, and cost some eleven times more.

```
 offers, as their counterparties tell them ─► one table ◄── queries ──┐
 ads in front, read whole ────────────────────────────────────────────┼─► agent ─► pick
 the web ─────────────────────────────────────────────────────────────┘
```

- **Sheet**: every offer found as one table, `offers`: a column for its number, title, source, address, price and
  currency, and one for each thing the ads say of themselves. An ad that doesn't say leaves its cell empty.
- **Queries** are the agent's own SQL over that table, one `SELECT` each, run on a copy in memory that holds nothing
  else, for five seconds at most. It gets forty rows back, so counting and comparing are the query's work.
- **Pick**: the agent's advice in its own words, and the numbers of the offers it tells of, as many as it finds worth
  their money. The chat agent tells them in one message, as a friend would; it has the price and the address of each
  from the ad.
- **Ads** are read six at a time, and each thing an ad says is told once: a shop's record repeats most of what its offer
  says in typed values, and the agent pays for every letter it reads. What contradicts the offer stays.
- **Choice** is what is kept of it between turns: which ads were read whole, and the query that is to wake it.
- **What code still holds it to**: an offer is advised only when its ad was read whole; every link stands in something
  that was read; the waking query runs and selects numbers.
- **Watching** costs no model until something matches: the query is asked again after each look, and the agent is woken
  only by what it finds and didn't before.

There are no criteria and no score, so two runs over the same offers may choose differently, and nothing but the agent's
own words says why.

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
  manage tasks, react, tell what a task advises and show listings. An answer goes out as a reaction, then its words, then each listing it
  shows, and what went out is kept as it goes. Their instructions stay short and general.
- **Tasks** are started by the chat agent with a title and brief, and run in a worker pool, the person with the fewest
  open tasks first. Each has a plan, whose step under way is shown in a live Telegram message, places searches and waits to be woken. A task
  that reports is done unless told more or watched.
- **Searches** are listing searches and report orders. The log listener updates their sources and listings; a search
  closes when every source is done, and otherwise 3 min after the order for a source that never answered or keeps
  failing, and 10 min for one still looking. Closing a search wakes its task with a notice of what each source brought, how it said it would look and
  what it can't tell, and which didn't finish. An offer that comes later is kept all the same. A stopped or reported task's
  open orders are canceled, retried until the broker confirms.
- **Watching** turns each of a task's listing searches into a broker schedule: it looks now and again every cadence
  (hourly, every 6 or 12 hours, or daily) for 30 days by default, 1 to 90 when asked. A watch can be set on a reported
  task or one just started. Five minutes after a scheduled run brings something new or changed, so that one look is
  read together, the task's own query is asked again with no model, and the task is woken only by what that finds and didn't
  before. Stopping, expiring or
  failing a task ends its schedules and cancels their open runs.
- **The market, every morning.** At nine in Dubai each person's chat agent gets one notice of all they watch, and tells
  it in its own words: how many ads were seen since the last one, how many of them are new, and how many are gone. It comes on days
  nothing changed too. The count is of what the sources list ([rolls.md](../../docs/rolls.md)), not of what they delivered:
  - an ad is counted once, however many of a task's searches list it;
  - **new** is what came to a search after a source first told all it lists for it, so neither a watch just begun nor a
    source just added is all news;
  - **gone** is what two whole rolls in a row come without: sold, taken down, or no longer within the search, at a higher
    price say. Of the ads missing once, about one in ten was back at the next look;
  - a source that lists more than it can read adds to what is seen alone, one that tells no rolls (Telegram, noon,
    Amazon) isn't counted, and the notice says so of both.
- **Chapters** are append-only transcripts. A new chapter starts, with a recap from the store, when the model,
  instructions or tools change, when a chapter passes 100K tokens, or when a chapter was left in a state the API refuses. Turn-scoped system messages use the API's
  `clear_at` beta; server web search and fetch blocks are kept byte for byte.

## Rules held in code

- **Advice.** `advise` takes only offers whose ads the task read whole. How many, and how they are told, is the agents' to
  judge.
- **One task for one purchase.** `start_task` for something to buy is refused while the person has another such task,
  until the chat agent tells that task instead or says it is yet another thing.
- **Written as a person writes.** What the bot says is plain text: no bold, no lists, no cards and no buttons. Formatting
  breaks a stop check, and so does an address nothing it read has, or a message past what Telegram takes: the chat agent
  writes it once more. A task's live message is the one line of what it is doing. To stop or to watch, they say so.
- **Nothing left hanging.** A task that ends a turn with nothing open and nothing reported is sent back once; if it
  fails again, its last words are reported for it.
- **Limits.** A chat turn has 120 s and 20 tool calls. A task has 40 tool calls and an hour to each report, counted from
  when it was asked or told more; it is told when either is nearly over, and after it only `plan` and the reports run. A
  watching task owes no report, and has 40 calls a turn. One turn of a task has an hour and 60 tool calls. A task
  failing three turns in a row is marked failed and its person's chat hears of it.
- **Who may do what.** Only the chat agent talks to the person and manages tasks; only tasks place searches.

## Words

- **Session**: one agent's transcript and notices: a person's chat or a task.
- **Notice**: what wakes a session or waits for its next turn.
- **Chapter**: a part of a transcript sent to the model; recap starts the next chapter.
- **Task**: one thing to find out or buy, worked by its own agent.
- **Brief**: what the chat agent tells a task when it starts it: what is wanted and all that bears on it, nothing else.
- **Search**: one order at the broker: listings, or a report on what owners and testers say.
- **Listing**: one thing on offer a task found, numbered within the task; its **offer** is what it says in typed values.
- **Roll**: all a source lists for a search at one look, or as much as it can read.
- **Shelf**: what one source lists for one watched search, as its rolls tell it: each ad, when it came, and whether it is
  missed or gone.
- **Choice**: what is kept of a purchase between turns: the ads it read whole, and the query that wakes it.
- **Pick**: what a task tells its person to buy.
- **Variable**: what is measured or said of an offer, by one name wherever it comes from.
- **Report**: what a task tells the chat agent: words or a pick.
- **Fact**: one thing the chat agent noted about its person.
- **Skill**: a page of buyer's knowledge in `skills/`, read by name with `read_skill`.

## Tool surface

**Chat agent:** `web_search`, `web_fetch`, `start_task`, `tell_task`, `stop_task`, `watch_task`, `list_tasks`,
`read_task`, `show_listings`, `react`, `remember`, `forget`, `read_skill`.

**Task agent:** `web_search`, `web_fetch`, `plan`, `search_listings`, `report`, `read_skill`; to buy, `read_columns`,
`query_offers`, `read_ads`, `advise`; to find something out, `ask_around`, `read_reports`.

## Data

Its own SQLite file, `data/shopper.db`:

| Table | Holds |
|---|---|
| `sessions` | a chat or task session: chapter, edition, state, version |
| `entries` | a session's transcript, append-only by number, blocks as the API had them |
| `notices` | what waits for a session, whether it wakes it, and the turn that took it |
| `tasks` | title, brief, state, plan, watch, up to when its market was told, the message that asked, tries, when its report is due, version |
| `searches` | a task's orders: what was sought, sources, when placed, when over, the watch it belongs to |
| `watch_schedules` | a watched listing search: its cadence, broker schedule state and current run |
| `shelves` | what a source lists for a watched search: its ads, when each came and went, and whether its last roll was whole |
| `listings` | a task's things found, numbered within the task, with their offers |
| `choices` | the ads a buying task read whole, and the query that wakes it with what it finds already, version |
| `reports` | a task's reports: words or a pick, as JSON |
| `facts` | each person's noted facts |
| `answers` | what a person is told: words, a reaction, listings still to show, and whether it went out |
| `people`, `messages`, `live_messages`, `cursor` | access and Telegram delivery, live task messages, broker log position |

Findings and files are read from the broker, never copied. A fresh database starts with these tables; the errands'
tables were dropped.

## Running it

`shopper.toml`, next to its example, git-ignored:

| Key | Holds |
|---|---|
| `bot_token` | its bot's token from @BotFather, or the one the coordinator knows it by |
| `telegram` | where the Bot API is, Telegram's own by default; `TELEGRAM_API` overrides it |
| `llm_key` | the model key |
| `[chat]` / `[task]` | optional `model` and `effort`; defaults are Opus 5.6 at low effort for chat and medium for tasks |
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
             coverage, listings, reports; facts; pure
             buying/  an offer and its typed values
             choosing/  the sheet of offers, an agent's choice and its pick
             market/  a source's shelf, roll by roll, and the day's count of ads
  actions/   one file per action: messages/hear; sessions/take_turn, chapter and journal; tasks/*; searches/*;
             choosing/*; watches/*; memory/*;
             log/follow_tasks; answers/send_answers; live/paint_tasks; people/*
  agent/     chat.md and choosing.md; session_talk, chat_agent, task_agent; chat_tools, work_tools, choosing_tools, toolset,
             budget; wire and choosing_wire; text; recap; stop_checks; skills
  skills/    one page per skill  (cars-in-the-uae, choosing-what-to-buy, judging-a-listing,
             things-for-babies, prices)
  store/     SQLite repositories, the batch that commits them together, offer_sheets (queries), and migrations
  chat/      Telegram: inbox, and what the shopper says of its own
  app/       config, wiring, and the loops: listen, chat turns, task pool, log follow, close/cancel, paint
```

It shares, with the other bots: `libs/counterparty` (orders, log, findings), `libs/llm` (conversation, journal,
server tools, web search), `libs/operator`, `libs/telegram-bot`.

## Left out

- A router or Telegram topics: the chat agent keeps topics apart.
- Groups, voice, photos to models; a notice that the offer advised is sold.
- Rebuilding old errand data: cutover started on a fresh database.
