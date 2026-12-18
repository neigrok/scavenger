use counterparty::taking::api::{Api, Config as BrokerConfig};
use counterparty::taking::desk::Desk;
use counterparty::taking::open_orders::OpenOrders;
use counterparty::taking::stop;
use dubizzle_actions::orders::judge_order::JudgeOrder;
use dubizzle_actions::orders::look_for_order::LookForOrder;
use dubizzle_reader::LlmOrderReader;
use dubizzle_site::{Config as SiteConfig, DubizzleSite};
use dubizzle_store::Store;
use llm::claude::{Claude, Config as LlmConfig};
use llm::remembering::Remembering;

use crate::config::Settings;
use crate::error::Error;

pub async fn run(settings: &Settings) -> Result<(), Error> {
    // every setting is read before anything starts, so a missing one fails first
    let broker_token = settings.broker_token()?;
    let llm_key = settings.llm_key()?;

    let store = Store::open(&settings.database()).await?;

    let broker = Api::new(BrokerConfig {
        base: settings.broker(),
        token: broker_token,
        counterparty: settings.client(),
        title: "Dubizzle".to_owned(),
        description: "Cars, property and everything else for sale or rent on dubizzle.com, and \
                      what they are offered for"
            .to_owned(),
    })?;

    let site = DubizzleSite::new(SiteConfig::default());

    let claude = Claude::new(LlmConfig::new(
        &llm_key,
        &settings.order_model(),
        &settings.fallback_model(),
        "high",
        8000,
    ));
    let remembered_answers = store.remembered_answers(&claude.model_and_effort());
    let model = Remembering::new(Box::new(claude), Box::new(remembered_answers));
    let reader = LlmOrderReader::new(&model);

    let judge = JudgeOrder::new(&reader);
    let look = LookForOrder::new(&site, settings.search_every());
    let orders = OpenOrders::new();
    let desk = Desk::new(&broker, &judge, &store, &look, &orders);

    tokio::select! {
        () = desk.run() => Ok(()),
        stopped = stop::asked() => Ok(stopped?),
    }
}
