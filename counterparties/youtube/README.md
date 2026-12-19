# YouTube counterparty

Tells what is said about a thing, or a kind of thing, in YouTube videos when an order asks for a report
([report-orders.md](../../docs/report-orders.md)): what testers measured, what owners found after months, what broke.
It answers the same orders as the [open web counterparty](../openweb/README.md), beside it, so an order gets a report
from each, and finds nothing to buy.

```
 broker log ──follow──► a report order is offered ──read by its fields──► no, with a reason
                                                                    └──► yes
                                                                          │
 the model ◄── the thing and its questions ◄──────────────────────────────┘
     │
     └──► up to two searches more ──► YouTube, three searches at once (yt-dlp)
                                          │
              six videos at most ◄────────┘
                    │
                    └──► their captions ──► the model ──► claims at the moment they are said ──► report.json
```

It reaches the broker only through its API ([order-broker.md](../../docs/order-broker.md)), as the client `youtube`,
and registers to take orders. Following the broker, answering, and seeing each order through beside the others are
[`libs/counterparty`](../../libs/counterparty/README.md)'s, shared with every counterparty. What a report order asks and
what its report holds are [`libs/counterparty-domain`](../../libs/counterparty-domain/src/report.rs)'s, shared with the
open web counterparty.

---

## 1. Answering an order

A report order is read by its fields, without a model, by the judge every counterparty that writes reports shares
(`counterparty::taking::judge_report_order`): a no when it has no
`want`, no questions, or more than six, and an order for anything else is a no unread. The counterparty keeps nothing
and has no database: what an order is answered is worked out again after a restart, and its report is reserved under
an id made from the order and the counterparty, so a second is never posted.

## 2. The report

1. **The searches.** The thing is searched for by its name as the order gives it, whatever the model writes. The model
   adds up to two searches for what that one would miss: a recall, a known fault, a long-term review, a comparison
   the questions ask for. Three at most, none twice (`counterparty_domain::report::Searches`).
2. **The videos.** Each search shows ten. The first of each search goes before the second of any, none twice, and
   six at most are read. A short under a minute, a stream, and a talk over an hour are passed over: the one says
   nothing, the other is mostly about something else (`youtube_domain::shortlist`).
3. **The captions.** A video is read in the captions that say what is said as it is said: ones people wrote in the
   language it is spoken in, else YouTube's recognition of the speech, never a machine translation
   (`youtube_domain::tracks`). A video with neither is passed over. They are read in lines of half a minute, each from
   its moment, up to about forty minutes of talk (`youtube_domain::transcript`).
4. **The claims.** The model answers each question under its number with claims, each beginning with the video's
   number and the moment, as the transcript's line shows it. **A claim stands only on a video read, at a moment inside
   it** (`youtube_domain::watched`), and its `url` plays the video from that moment:
   `https://www.youtube.com/watch?v=…&t=252s`. Its `when` is the month the video was put up, from YouTube, not from the
   model. The model says who speaks, with the channel, so a reader can weigh it.

Speech recognition misspells names ("stoa yo-yo" for "Stokke YOYO"): the model writes them right, and in the language
the questions are in.

**Failing.** A search or a video that fails is passed over and logged. When every search fails, or every video read,
YouTube is turning the counterparty away, and the look is tried again after 5 s, then 15 s, and so on, until the order
ends. Searches that find no video to read make a report with nothing under each question: that nothing was found is an
answer too.

## 3. Crates

```
domain/    pure: video ids and moments, which caption track to read, transcripts, what to search and watch, which
           claims stand on the videos
actions/   write an order's report once; the ports to YouTube and to the model
ytdlp/     YouTube through yt-dlp: a search's videos, a video's caption tracks, and the captions themselves
model/     the model and its two instructions: what to search for, and what the videos say
app/       the binary: config, wiring
```

yt-dlp runs as a process for each search and each video, six at once for all orders together, each given a minute.
The captions are fetched from the address yt-dlp gives, in json3, which tells each piece's moment.

## 4. Running it

Copy `youtube.example.toml` to `youtube.toml` and put a Claude API key in it. Add a counterparty `youtube` to
`infra/clients.toml` and restart the broker. Outside the image, yt-dlp has to be on PATH, or named in `youtube.toml`.

```
cargo run -p youtube
docker compose -f infra/compose.yaml up -d --build youtube
```

The image installs yt-dlp's latest release each time it is built. YouTube changes its pages often, and yt-dlp keeps up
in its releases: when every search starts failing, rebuild the image first. yt-dlp warns that without a JavaScript
runtime some video formats may be missing; the counterparty downloads no video, and searches and captions need none.
