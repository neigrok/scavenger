# First car: Dubai

Everything needed to choose, check, negotiate and buy a first car in Dubai: live market data, cost models, research, checklists and a tracker for the cars you're considering.

**Situation** (`config/profile.yaml`): first license (Dec 2026), age 25–30, family of 3, city + highway, **~73,000 AED all-in**, used, cash or loan (whichever is actually cheaper).

> **Current findings:** see [`FINDINGS.md`](FINDINGS.md). Regenerate the numbers any time with the commands below.

---

## The funnel

| # | Stage | What you do | Tools / docs |
|---|---|---|---|
| 1 | **Needs & budget** | Set budget, km/year, ownership years and weights | `config/profile.yaml` · `car budget` · `car costs` |
| 2 | **Which models?** | Rank ~28 model generations on reliability, safety, cost of ownership, space, resale | `car score` · `research/model-notes.md` · `data/models.csv` |
| 3 | **Cash or loan?** | Compare a bank loan (flat rate → real APR) with keeping cash in a deposit | `car loan --price 60000` |
| 4 | **New vs used check** | Do new budget cars with promos beat used? | `car tco --include-new` · `research/new-vs-used.md` |
| 5 | **Market scan** | Pull live listings; fit fair prices per model/year/km | `car scrape` · ask Claude to “refresh Dubizzle” · `car market` |
| 6 | **Find specific cars** | Rank listings by model quality + price vs fair − red flags | `car deals` · `docs/02-red-flags.md` |
| 7 | **Contact sellers** | Ask the 9 questions; get the VIN before viewing | `docs/04-seller-questions.md` · `car vin <VIN>` · `car track add <url>` |
| 8 | **View & inspect** | Your 40-min check, then a professional inspection | `docs/03-inspection-checklist.md` |
| 9 | **Negotiate** | Open at `open_offer`, never above `walk_away` | `docs/05-negotiation.md` |
| 10 | **Paperwork** | Insurance → RTA transfer → payment | `docs/06-paperwork.md` · `research/uae-buying-process.md` |
| 11 | **First month** | Salik, child seat, service, tint, emergency kit | `docs/07-first-month.md` |

Dashboard of everything: `car report` → `reports/report.html`.

## Setup

Needs [uv](https://docs.astral.sh/uv/) (installed).

```bash
cd ~/Desktop/car
uv sync                 # once
uv run car -h           # list commands
```

(`uv run car …` everywhere; or `source .venv/bin/activate` once and type `car …`.)

## Commands

| Command | What it does |
|---|---|
| `car scrape` | Pulls all candidate models from DubiCars (~30 listings/page, price-sorted) and CarSwitch into `data/listings/raw/<source>_<date>T<time>.csv` (one file per run). Re-run weekly: repeated snapshots track price drops and time on market. `--models toyota-camry-xv70,...` to limit. |
| `car dubizzle plan\|js\|ingest` | Dubizzle is read by Claude in **your own Chrome** (it blocks bots, so there is no headless scraper). Ask Claude to *refresh Dubizzle*: it follows `.claude/skills/dubizzle-refresh/SKILL.md`, about 10 min and ~1,600 listings, without taking over your screen. `ingest` reads the rows from Claude Code's local session logs and writes `data/listings/raw/dubizzle_<date>T<time>.csv` (one file per run). |
| `car market` | Per model generation: depreciation %/yr, cost per 10k km, import discount, GCC share, and a fair-price table by model year. |
| `car budget` | Max sticker price your all-in budget allows (after RTA fees, inspection, setup, first-year insurance). |
| `car tco` | N-year total cost of ownership for the newest affordable year of each model, cash and loan, in today's money. `--include-new`, `--years 3`, `--km 25000`, `--model X --year 2020 --price 52000`. |
| `car score` | Weighted ranking (weights in `profile.yaml`). Writes `reports/ranking.csv`, `reports/tco.csv`. |
| `car pulse plan\|js\|ingest\|log` | The watch (every 3 hours, 08:00–23:00). Claude reads **your band** (min year, max km, budget cap; models scoring ≥ 80, ~14 pages, newest first) on Dubizzle in your Chrome, keeps only what changed since the last check (new, re-priced, gone), and `ingest` saves it and prints `ALERT` lines for new or cheaper ads with pick ≥ `pulse.alert_pick` (config/profile.yaml) and for any change to a car in your funnel (`car track`). Every check rebuilds the dashboard. `car pulse log` shows the history (`reports/pulse.log`). |
| `car changes` | Compares each site's last two scrapes: new ads, ads gone (sold or removed), price changes, rated like `car deals`. Writes `reports/changes_<date>.csv`. |
| `car deals` | Ranks live listings (ads missing from their site's latest scrape are left out): pick score, fair price, value %, suggested opening offer and walk-away, red-flag labels. Writes `reports/deals_<date>.csv`. |
| `car loan --price P` | Cash vs loan: real APR, total interest, present-value comparison, break-even flat rate. |
| `car vin <VIN> --year Y --model id` | Check digit, plant country, NHTSA decode, import red flags, links for auction-history checks. |
| `car track add <url>` / `set <id> --status … --note …` / `list` | Your funnel of specific cars → `data/pipeline.csv`. |
| `car costs` | Every cost assumption in use, and which are unverified fallbacks. |
| `car report` | Builds the HTML dashboard. |

## Files

```
config/profile.yaml          your inputs: budget, usage, payment, insurance, filters, weights
data/
  catalog.csv                model generations in scope (+ DubiCars URL slug, year range)
  models.csv                 researched attributes: reliability, safety, fuel, boot, issues, heat notes
  uae_costs.yaml             RTA fees, insurance rates, fuel, Salik, loan rules, deposit rates (sourced)
  new_cars.csv               new-car alternatives with current UAE prices & promos
  depreciation.csv           UAE depreciation by brand/segment
  vin_origin.csv             GCC vs North-American VIN prefixes per model
  listings/raw/              scraped snapshots (one file per source per day)
  listings/manual.csv        add Cars24 / showroom / other cars by hand (same columns)
  pipeline.csv               the cars you're actively pursuing
research/                    sourced research notes (process, models, new vs used)
docs/                        checklists and playbooks for each funnel stage
reports/                     generated outputs (ranking, tco, deals, report.html)
src/carbuy/                  the code
```

## Telegram: good ads with funnel buttons

Each good ad the watch finds arrives in Telegram as a first-glance review: **rating /100** (the pick score) with a
verdict (EXCELLENT ≥90 · STRONG ≥85 · GOOD ≥80 · FAIR ≥70 · WEAK), a summary (price vs fair, km per year, seller),
opening offer and walk-away price, pros, risks, and **what to check if you proceed**: model-specific items from
`data/model_checks.yaml` (year-aware), proof for whatever the seller claims in the title, VIN/lien/fines, and an
inspection. `car review <link or id>` prints the same review for any scraped ad (`--send` also sends it to Telegram).

It comes with buttons: **⭐ Shortlist / ✖ Skip**, then **📞 Contacted →
🔎 VIN checked → 👀 Viewed → 🔧 Inspected → 🤝 Negotiating → ✅ Bought** (or ✖ Reject). Every tap updates
`data/pipeline.csv` (the same funnel as `car track`) and the dashboard; the message shows the next step. Reply to an ad
with text to save a note on that car. Send `/funnel` for the list. Skipped ads never alert again; any change to a car in
your funnel always alerts. Only your chat is answered.

Setup once:
1. In Telegram, message **@BotFather** → `/newbot` → pick a name → it gives you a token.
2. Paste the token after `TELEGRAM_BOT_TOKEN=` in `config/telegram.env` (stays on this laptop, git-ignored).
3. Send `/start` to your new bot, then run `car telegram setup` (links your chat) and `car telegram test`.
4. `car telegram bot` listens for your taps; Claude keeps it running in the background alongside the watch.

## Automatic watch

Runs inside an open Claude Code session (schedules live in that session, max 30 days):

| When | What | Skill |
|---|---|---|
| every 3 hours, 08:00–23:00 | your band on Dubizzle via Chrome, ~2 min; notification for alerts | `.claude/skills/car-pulse` |
| daily ~06:43 | CarSwitch; full Dubizzle sweep on Mon + Thu; `car changes`, dashboard, one-line digest | `.claude/skills/car-morning` |

If Dubizzle shows a check, the watch pauses and you get one notification (the dashboard says so too): reload the Dubizzle tab, clear the check and tell Claude *cleared*; it checks right away. Hourly checks were dropped on 11 Dec because Dubizzle challenged them within ~45 minutes.
Keep the Dubizzle tab Claude opened (you can minimize its window). To restart the schedule in a new session: ask Claude to
*start the car watch* (`/car-pulse` at `7 8-23/3 * * *`, `/car-morning` at 06:43).

## Data sources & limits
- **DubiCars**: UAE-wide, dealer and private. Since 11 Dec its site answers the scraper with a Cloudflare challenge (HTTP 403), so `car scrape` gets nothing from it; its last snapshot is 10 Dec. Asking prices, not sold prices: real deals close ~3–8% lower.
- **CarSwitch**: inspected cars; spec (GCC/import) isn't exposed, so it's marked `unknown`.
- **Dubizzle** blocks bots, so it's read through your own Chrome by Claude at a human pace, and only when you ask (or on a schedule you set). If Dubizzle shows a challenge page, the run stops and Claude asks you to clear it yourself in the open tab; it never tries to get past it. Two runs in one day at ~3 s/page triggered one, so runs now go at ~7 s/page (~8 min).
- **YallaMotor** blocks automated access: add cars by hand to `data/listings/manual.csv`.
- The same car is often listed on several sites. Rows with the same model, year, km and price count once (`also_on` names the other sites).
- The fair-price model is fitted per model generation: `log(price) ~ age + km + engine + import + private seller`. Where a generation has fewer than 15 listings it falls back to a pooled model (shown as `pooled=True`, wider error).
- Cost figures in `data/uae_costs.yaml` carry source comments; `car costs` lists any value still on a fallback estimate.
# scavenger
