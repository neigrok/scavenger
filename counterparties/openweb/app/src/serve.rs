use counterparty::taking::answers::NoneKept;
use counterparty::taking::api::{Api, Config as BrokerConfig};
use counterparty::taking::desk::Desk;
use counterparty::taking::judge_report_order::JudgeReportOrder;
use counterparty::taking::open_orders::OpenOrders;
use counterparty::taking::stop;
use llm::claude::{Claude, Config as LlmConfig};
use openweb_actions::reports::write_report::WriteReport;
use openweb_researcher::llm_researcher::LlmResearcher;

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
        title: "the web".to_owned(),
        description: "Reports on things from the open web: what owners complain of, tests, recalls"
            .to_owned(),
    })?;

    // somebody waits for the report, and its work is to pick out what pages say: low effort does both
    let claude = Claude::new(LlmConfig::new(
        &llm_key,
        &settings.model(),
        &settings.fallback_model(),
        "low",
        8000,
    ));
    let researcher = LlmResearcher::new(&claude);

    let look = WriteReport::new(&researcher);
    let judge = JudgeReportOrder::new("owners, tests and authorities");
    let orders = OpenOrders::new();
    let desk = Desk::new(&broker, &judge, &NoneKept, &look, &orders);

    tokio::select! {
        () = desk.run() => Ok(()),
        stopped = stop::asked() => Ok(stopped?),
    }
}
