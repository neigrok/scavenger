use counterparty::taking::answers::NoneKept;
use counterparty::taking::api::{Api, Config as BrokerConfig};
use counterparty::taking::desk::Desk;
use counterparty::taking::judge_report_order::JudgeReportOrder;
use counterparty::taking::open_orders::OpenOrders;
use counterparty::taking::stop;
use llm::claude::{Claude, Config as LlmConfig};
use reddit_actions::reports::write_report::WriteReport;
use reddit_api::reddit_api::RedditApi;
use reddit_model::llm_reader::LlmReader;

use crate::config::Settings;
use crate::error::Error;

pub async fn run(settings: &Settings) -> Result<(), Error> {
    // every setting is read before anything starts, so a missing one fails first
    let broker_token = settings.broker_token()?;
    let llm_key = settings.llm_key()?;
    let app = settings.reddit_app()?;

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
    let reddit = RedditApi::new(app);

    let look = WriteReport::new(&reddit, &reader);
    let judge = JudgeReportOrder::new("owners and others on Reddit");
    let orders = OpenOrders::new();
    let desk = Desk::new(&broker, &judge, &NoneKept, &look, &orders);

    tokio::select! {
        () = desk.run() => Ok(()),
        stopped = stop::asked() => Ok(stopped?),
    }
}
