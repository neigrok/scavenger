use finder::answers::NoneKept;
use finder::api::{Api, Config as BrokerConfig};
use finder::desk::Desk;
use finder::open_orders::OpenOrders;
use finder::stop;
use llm::claude::{Claude, Config as LlmConfig};
use openweb_actions::orders::judge_order::JudgeOrder;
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
        finder: settings.client(),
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
    let orders = OpenOrders::new();
    let desk = Desk::new(&broker, &JudgeOrder, &NoneKept, &look, &orders);

    tokio::select! {
        () = desk.run() => Ok(()),
        stopped = stop::asked() => Ok(stopped?),
    }
}
