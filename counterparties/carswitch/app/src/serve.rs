use carswitch_actions::catalogue::ReadCatalogue;
use carswitch_actions::index::{Every, KeepIndex};
use carswitch_domain::heat::HeatRules;
use carswitch_site::Site;
use counterparty::taking::api::{Api, Config as BrokerConfig};
use counterparty::taking::desk::Desk;
use counterparty::taking::open_orders::OpenOrders;
use counterparty::taking::stop;
use llm::claude::{Claude, Config as LlmConfig};
use llm::remembering::Remembering;
use used_cars::reader::LlmOrderReader;
use used_cars::store::Store;
use used_cars::web_photos::WebPhotos;
use used_cars_actions::index::{LookThroughIndex, SharedIndex};
use used_cars_actions::orders::JudgeOrder;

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
        title: "CarSwitch".to_owned(),
        description: "Used cars for sale on carswitch.com".to_owned(),
    })?;

    let site = Site::new(carswitch_site::Config {
        two_captcha_key: settings.two_captcha_key(),
        chrome: settings.chrome(),
        headless: settings.headless(),
        ..carswitch_site::Config::default()
    });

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
    let catalogue = ReadCatalogue::new(&site).run().await?;

    let judge = JudgeOrder::new(&reader, &catalogue);
    let index = SharedIndex::new();
    let photos = WebPhotos::new();
    let look = LookThroughIndex::new(&site, &photos, &index);
    let orders = OpenOrders::new();
    let desk = Desk::new(&broker, &judge, &store, &look, &orders);

    // no order is looked for before the index holds all of carswitch.com
    let keep = KeepIndex::new(&site, &catalogue, &index, &orders, HeatRules::default());
    keep.walk().await?;
    keep.recall_deliveries(&broker).await?;

    let every = Every {
        latest: settings.latest_every(),
        hot: settings.hot_every(),
        walk: settings.walk_every(),
    };

    tokio::select! {
        () = keep.run(every) => Ok(()),
        () = desk.run() => Ok(()),
        stopped = stop::asked() => Ok(stopped?),
    }
}
