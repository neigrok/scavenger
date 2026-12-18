use counterparty::taking::api::{Api, Config as BrokerConfig};
use counterparty::taking::desk::Desk;
use counterparty::taking::open_orders::OpenOrders;
use counterparty::taking::stop;
use llm::claude::{Claude, Config as LlmConfig};
use llm::remembering::Remembering;
use noon_actions::orders::judge_order::JudgeOrder;
use noon_actions::searches::run_searches::RunSearches;
use noon_reader::llm_order_reader::LlmOrderReader;
use noon_site::{Config as SiteConfig, NoonSite};
use noon_store::Store;

use crate::config::Settings;
use crate::error::Error;

pub async fn run(settings: &Settings) -> Result<(), Error> {
    // every setting is read before anything starts, so a missing one fails first
    let broker_token = settings.broker_token()?;
    let llm_key = settings.llm_key()?;
    let profiles = settings.profiles()?;

    let store = Store::open(&settings.database()).await?;

    let broker = Api::new(BrokerConfig {
        base: settings.broker(),
        token: broker_token,
        counterparty: settings.client(),
        title: "noon.com".to_owned(),
        description:
            "New things of nearly every kind sold on noon.com in the UAE, some electronics renewed"
                .to_owned(),
    })?;

    let site = NoonSite::new(SiteConfig {
        profiles,
        cookies: settings.cookies(),
        proxy: settings.proxy(),
        solver_key: settings.solver_key(),
        ..SiteConfig::default()
    })?;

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
    let look = RunSearches::new(&site, settings.search_every());
    let orders = OpenOrders::new();
    let desk = Desk::new(&broker, &judge, &store, &look, &orders);

    tokio::select! {
        () = desk.run() => Ok(()),
        stopped = stop::asked() => Ok(stopped?),
    }
}
