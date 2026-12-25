# Shopper

A Telegram bot for a few people: one chat agent answers questions and starts background tasks for things to buy or find
out. The chat agent talks to the person; each task has its own transcript and brief, searches listings and the open web,
waits for results, and reports back to the chat agent. A task that buys finds out what decides the purchase and what is
true of the offers; the domain ranks every offer by that, and the task advises the one that leads. A task can be watched
for a better offer on a schedule.

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client `shopper`.
It places orders and never takes them, so it never registers.

```
 person ◄──► chat agent ── start / tell / stop / read / watch ──► task ──► searches at the broker
                 ▲                                                 │
                 │◄──────────── report / advice ───────────────────┘
                 │
          sessions · chapters · facts · tools
```

There are two ways to choose, side by side while they are compared: a [ranking](#how-a-purchase-is-decided) the domain
works out from what an agent finds out, and [one agent](#how-one-agent-chooses) that queries the offers and chooses by its
own judgement. `[task] buyer` says which works what is asked for next. To compare them, two shoppers run side
by side behind one bot, each with its own database: [the coordinator](../../coordinator/README.md).

## How a purchase is decided

With `buyer = "ranking"`, the agent never picks an offer. It writes down two things, criteria and facts, and the domain works out the rest, over
every offer found and again whenever either changes.

```
 offers, as their counterparties tell them ─┐
 kinds: facts looked up once, with sources ─┼─► dossiers ─► fair prices ─► ranking ─► advice
 checks: ads read whole by a sceptic ───────┤                  ▲              ▲
 seller's answers, as the person tells them ┘                  │              │
                                                               └── criteria ──┘
```

- **Offers** come in typed values ([offers.md](../../docs/offers.md)), whatever the source. One found again is kept as it
  is told now, under its number.
- **Criteria** are limits, which rule an offer out, and wishes, each a variable with a weight and a scale. They say as
  well which offers' prices are read against each other, what moves a price among those, how long the thing is kept, and
  from what score an offer is good enough: the bar.
- **Concerns** are what can go wrong with anything bought, whatever it is: harm, failure, fit, cost, parting and past.
  Every wish answers one of them, and criteria that leave one with neither a wish nor a reason are refused. What share
  of the decision each was is told with the advice.
- **Omissions** are what the person's words ask for that the criteria don't weigh. A sceptic who sees only those words,
  the criteria and what leads by them names each with a quote of theirs: once as the criteria are written, once more
  beside the finalists, and again only when the person has told more. Each stays open until it is weighed, or set aside
  for a reason the person is told.
- **Kinds** hold what is true of every offer of a model, trim or generation, each fact with the page that says so, which
  the task must have read, and what was looked for and nobody says. They belong to nobody's purchase and are used in the
  next ones.
- **Fair price** is worked out from the offers of a kind, by what moves the price among them, now and after the time it
  is kept; or it isn't, when they are too few to tell. What follows from it are `below_fair_percent`, `loss_a_year` and
  `cost_a_year`. What wears costs more to keep up each year: such a cost says by how much it rises, the fact it rests on
  says how used a one it is told of, and each offer is charged by its own age and distance, halfway through the time it is
  kept. A figure that doesn't say how used a one it is of is refused. What is lost in a year is what is paid less what it
  sells for after, so paying over the fair price costs and paying under it saves: by half of the difference, as the other
  half is taken for what the ad doesn't say. An offer 25% below its fair price is taken for a doubt, not for a bargain.
- **Ranking** holds every offer: a place with its score by part, or the limit that keeps it out. It names which wishes
  the lead rests on, which is what is worth asking the person.
- **Prospects** say how far a ranking can be trusted. A kind nobody looked up scores low only for that, so each that
  would lead, were its open facts as good as the best of the others, is a contender to be looked up first. An offer whose
  ad leaves things out scores low only for that too, and nobody but its seller can say them: one that would lead, were its
  seller to say well of the three that weigh most, is one to ask about, the nearest to the lead as it stands first: the
  one that could go furthest is only the one that says least. What the lead's own ad leaves out as well isn't asked, as it
  tells the two apart by nothing. A fact that alone carries the lead is named with its page, to the agent and
  to the person.
- **Checks**: the leading twenty, and the first eight to ask about, are read whole by a model that sees one ad at a time
  and never the ranking. It corrects facts, each by a quote that must be in the ad, and raises doubts; the ranking follows.
  The first three, and the first to ask about, must have been read before anything is advised.
- **Advice** is one offer, or that nothing is good enough yet with the one that comes nearest, and at most one beside it:
  the one to ask about first, as it would lead by its seller's word, or else the next in the ranking. An offer short of the
  bar only by one or two things its seller can say is advised on that condition. An advice waits until no omission and no
  contender is open; near the end of the task's time it goes out all the same, and says what was left open. The agent's
  names for the offers are held to the ranking, what is open of an offer has to come with what to ask its seller, and the figures are the shopper's own.
- **Seller's answers** are what the seller of one offer told the person, kept in the words they passed on, which must be in
  what the task was told. An answer stands over what the ad says, however often the offer is found again, and everything
  is ranked anew by it.
- **What they say against an offer** changes the criteria or a fact, and everything is ranked anew.

## How one agent chooses

With `buyer = "choosing"`, one agent holds the whole purchase in its head, and code only gives it the means.

```
 offers, as their counterparties tell them ─► one table ◄── queries ──┐
 ads in front, read whole ────────────────────────────────────────────┼─► agent ─► pick
 the web ─────────────────────────────────────────────────────────────┘
```

- **Sheet**: every offer found as one table, `offers`: a column for its number, title, source, address, price and
  currency, and one for each thing the ads say of themselves. An ad that doesn't say leaves its cell empty.
- **Queries** are the agent's own SQL over that table, one `SELECT` each, run on a copy in memory that holds nothing
  else, for five seconds at most. It gets forty rows back, so counting and comparing are the query's work.
- **Pick**: one offer to take, or the nearest to one, and at most one beside it: to ask about first, or the next
  best. When its person asks for more to choose from, up to three. The agent argues it and estimates what such offers ask and what a year costs; the price is the ad's own.
- **Choice** is what is kept of it between turns: which ads were read whole, and the query that is to wake it.
- **What code still holds it to**: an offer is picked only when its ad was read whole; the first is one to take or the
  nearest, and those beside it are not; lines are short; the waking query runs and selects numbers.
- **Watching** costs no model until something matches: the query is asked again after each look, and the agent is woken
  only by what it finds and didn't before.

It has no criteria, kinds, checks or score, so two runs over the same offers may choose differently, and nothing but its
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
  manage tasks, react, and show advice or listings. An answer goes out as a reaction, then its words, then each listing it
  shows, and what went out is kept as it goes. Their instructions stay short and general.
- **Tasks** are started by the chat agent with a title and brief, and run in a worker pool, the person with the fewest
  open tasks first. Each has a plan shown in a live Telegram message, places searches and waits to be woken. A task
  that reports is done unless told more or watched.
- **Searches** are listing searches and report orders. The log listener updates their sources and listings; a search
  closes when every source is done, and otherwise 3 min after the order for a source that never answered or keeps
  failing, and 10 min for one still looking. Closing a search wakes its task with a notice of what each source brought, how it said it would look and
  what it can't tell, and which didn't finish. An offer that comes later is kept all the same. A stopped or reported task's
  open orders are canceled, retried until the broker confirms.
- **Watching** turns each of a task's listing searches into a broker schedule: it looks now and again every cadence
  (hourly, every 6 or 12 hours, or daily) for 30 days by default, 1 to 90 when asked. A watch can be set on a reported
  task or one just started. Five minutes after a scheduled run brings something new or changed, so that one look is
  read together, the offers are ranked with no model asked. The task is woken only when one past the bar leads over the
  offer it advised, and it has that one checked before it advises anew. Stopping, expiring or
  failing a task ends its schedules and cancels their open runs.
- **Chapters** are append-only transcripts. A new chapter starts, with a recap from the store, when the model,
  instructions or tools change, when a chapter passes 100K tokens, or when a chapter was left in a state the API refuses. Turn-scoped system messages use the API's
  `clear_at` beta; server web search and fetch blocks are kept byte for byte.

## Rules held in code

- **Advice.** `advise` takes only the offers the ranking leads with, in its order, once they were read whole; anything
  else is refused with what the ranking says instead. To change the advice, a criterion or a fact has to change. While
  there is time, it is refused as well for what the criteria leave out of the person's words, for a wish nobody says
  anything about, and for a kind that may lead yet.
- **Sources.** `note_kind` takes a fact only from an address the task read: a web search result, a fetched page, a report
  claim, or a listing.
- **One task for one purchase.** `start_task` for something to buy is refused while the person has another such task,
  until the chat agent tells that task instead or says it is yet another thing.
- **Laid out to be read at a glance.** The chat agent's words may have bold and points, which are drawn as Telegram draws
  them; any other Markdown breaks a stop check, and it writes them once more. What speaks for and against an advised
  offer, and what to ask, are lines, four of each at most and none past 120 characters. The shopper's own labels are in
  the language of the advice, English or Russian; the score's parts and how the offer was chosen are folded under it.
- **No advice without a word.** What the model writes before a tool call isn't an answer, so an answer that shows an
  advice and says nothing is sent back for its words once.
- **Nothing left hanging.** A task that ends a turn with nothing open and nothing reported is sent back once; if it
  fails again, its last words are reported for it.
- **Limits.** A chat turn has 120 s and 20 tool calls. A task has 150 tool calls, or 40 when one agent chooses, and an
  hour to each report, counted from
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
- **Search**: one order at the broker: listings, or a report on what owners and testers say.
- **Listing**: one thing on offer a task found, numbered within the task; its **offer** is what it says in typed values.
- **Purchase**: what a task that buys decides by: its criteria.
- **Choice**: what is kept of a purchase one agent chooses in: the ads it read whole, and the query that wakes it.
- **Pick**: what that agent tells its person to buy.
- **Variable**: what is measured or said of an offer, by one name wherever it comes from.
- **Dossier**: all that is known of one offer, and whose word each thing is.
- **Concern**: one of six questions every purchase has to answer.
- **Contender**: a kind that may lead yet, once what nobody has looked up of it is known.
- **Omission**: something the person's words ask for that nothing weighs.
- **Report**: what a task tells the chat agent: words or advice.
- **Fact**: one thing the chat agent noted about its person.
- **Skill**: a page of buyer's knowledge in `skills/`, read by name with `read_skill`.

## Tool surface

**Chat agent:** `web_search`, `web_fetch`, `start_task`, `tell_task`, `stop_task`, `watch_task`, `list_tasks`,
`read_task`, `show_advice`, `show_listings`, `react`, `remember`, `forget`, `read_skill`.

**Every task agent:** `web_search`, `web_fetch`, `plan`, `search_listings`, `report`, `read_skill`.

**For a ranking:** `read_variables`, `read_offers`, `read_offer`, `set_criteria`, `note_kind`, `rank_offers`,
`check_finalists`, `advise`, `ask_around`, `read_reports`.

**For one agent's choice:** `read_columns`, `query_offers`, `read_ads`, `advise`.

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
| `listings` | a task's things found, numbered within the task, with their offers and the person's mark |
| `purchases` | what decides a buying task's purchase, version |
| `choices` | the ads one choosing agent read whole, and the query that wakes it with what it finds already, version |
| `kinds` | what was looked up of a model, trim or generation: which offers it covers, facts with sources, version |
| `checks` | what came of reading a listing whole, as it was delivered then |
| `reports` | a task's reports: words, an advice or a pick, as JSON |
| `facts` | each person's noted facts |
| `answers` | what a person is told: words, a reaction, listings still to show, and whether it went out |
| `people`, `messages`, `live_messages`, `showings`, `cursor` | access and Telegram delivery, live task messages, shown listings, broker log position |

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
| `[task] buyer` | who chooses: `ranking` (the default), or `choosing`. A task goes on with whoever began it |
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
             buying/  offers, kinds, checks and dossiers; criteria, fair prices, ranking, advice
             choosing/  the sheet of offers, an agent's choice and its pick
  domain/tests/replay/  a purchase of a car played over 1,412 real ads, held to what a careful human search chose
  actions/   one file per action: messages/hear; sessions/take_turn, chapter and journal; tasks/*; searches/*; purchases/*;
             choosing/*; watches/*; memory/*;
             log/follow_tasks; answers/send_answers; buttons/press_button; live/paint_tasks; people/*
  agent/     chat.md, ranking.md and choosing.md; session_talk, chat_agent, task_agent; chat_tools, work_tools, toolset,
             budget; ranking_tools and purchase_wire; choosing_tools and choosing_wire; wire; llm_checker and checker.md; text; recap; stop_checks; skills
  skills/    one page per skill  (cars-in-the-uae, choosing-what-to-buy, judging-a-listing,
             things-for-babies, prices)
  store/     SQLite repositories, the batch that commits them together, offer_sheets (queries), and migrations
  chat/      Telegram: inbox, pages, advice and listings messages
  app/       config, wiring, and the loops: listen, chat turns, task pool, log follow, close/cancel, paint
```

It shares, with the other bots: `libs/counterparty` (orders, log, findings), `libs/llm` (conversation, journal,
server tools, web search), `libs/operator`, `libs/telegram-bot`.

## Left out

- A router or Telegram topics: the chat agent keeps topics apart.
- Groups, voice, photos to models; a notice that the offer advised is sold.
- Rebuilding old errand data: cutover started on a fresh database.
