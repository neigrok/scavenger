use counterparty::taking::answers::NoneKept;
use counterparty::taking::api::{Api, Config as BrokerConfig};
use counterparty::taking::desk::Desk;
use counterparty::taking::judge_report_order::JudgeReportOrder;
use counterparty::taking::open_orders::OpenOrders;
use counterparty::taking::stop;
use llm::claude::{Claude, Config as LlmConfig};
use reddit_actions::reports::write_report::WriteReport;
use reddit_archives::arctic_shift::ArcticShift;
use reddit_archives::fallback::Fallback;
use reddit_archives::pull_push::PullPush;
use reddit_model::llm_reader::LlmReader;

use crate::config::Settings;
use crate::error::Error;

pub async fn run(settings: &Settings) -> Result<(), Error> {
    // every setting is read before anything starts, so a missing one fails first
    let broker_token = settings.broker_token()?;
    let llm_key = settings.llm_key()?;

    let broker = Api::new(BrokerConfig {
        base: settings.broker(),
        token: broker_token,
        counterparty: settings.client(),
        title: "Reddit".to_owned(),
        description:
            "Reports on things from Reddit threads: owners after months of use, faults, local experience"
                .to_owned(),
    })?;

    // somebody waits for the report, and its work is to pick out what is said: low effort does both
    let claude = Claude::new(LlmConfig::new(
        &llm_key,
        &settings.model(),
        &settings.fallback_model(),
        "low",
        8000,
    ));
    let reader = LlmReader::new(&claude);

    // Reddit itself answers nothing without an app of one's own: its archives are read instead, Arctic Shift first,
    // which is quicker and more up to date, and PullPush when it fails or can't, as for a search in no subreddit
    let arctic_shift = ArcticShift::new(&settings.arctic_shift());
    let pull_push = PullPush::new(&settings.pull_push());
    let reddit = Fallback::new(&arctic_shift, &pull_push);

    let look = WriteReport::new(&reddit, &reader);
    let judge = JudgeReportOrder::new("owners and others on Reddit");
    let orders = OpenOrders::new();
    let desk = Desk::new(&broker, &judge, &NoneKept, &look, &orders);

    tokio::select! {
        () = desk.run() => Ok(()),
        stopped = stop::asked() => Ok(stopped?),
    }
}
