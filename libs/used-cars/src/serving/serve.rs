use counterparty::taking::api::{Api, Config as BrokerConfig};
use counterparty::taking::desk::Desk;
use counterparty::taking::open_orders::OpenOrders;
use counterparty::taking::stop;
use llm::claude::{Claude, Config as LlmConfig};
use llm::remembering::Remembering;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::util::SubscriberInitExt;
use used_cars_actions::index::{KeepStock, LookThroughIndex, SharedIndex};
use used_cars_actions::orders::JudgeOrder;
use used_cars_actions::site::Stock;
use used_cars_domain::ad::Ad;
use used_cars_domain::catalogue::Catalogue;

use crate::reader::LlmOrderReader;
use crate::serving::{Error, Settings};
use crate::store::Store;
use crate::web_photos::WebPhotos;

// runs the counterparty of a site that is read whole each time, until it is asked to stop
pub async fn serve(settings: &Settings, site: &dyn Stock) -> Result<(), Error> {
    let log_filter =
        EnvFilter::builder().with_default_directive(LevelFilter::INFO.into()).from_env_lossy();
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_span_list(false)
        .with_env_filter(log_filter)
        .finish()
        .init();

    // every setting is read before anything starts, so a missing one fails first
    let broker_token = settings.broker_token()?;
    let llm_key = settings.llm_key()?;

    let market = site.market();
    let store = Store::open(&settings.database()).await?;

    let broker = Api::new(BrokerConfig {
        base: settings.broker(),
        token: broker_token,
        counterparty: settings.client(),
        title: market.name().to_owned(),
        description: format!("Used cars for sale on {}", market.domain()),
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

    // no order is judged before the index holds all the site sells
    let index = SharedIndex::new();
    let keep = KeepStock::new(site, &index);
    keep.walk().await?;

    let stock = index.snapshot().ads().cloned().collect::<Vec<Ad>>();
    let catalogue = Catalogue::from_stock(market, &stock);

    let judge = JudgeOrder::new(&reader, &catalogue);
    let photos = WebPhotos::new();
    let look = LookThroughIndex::new(site, &photos, &index);
    let orders = OpenOrders::new();
    let desk = Desk::new(&broker, &judge, &store, &look, &orders);

    tokio::select! {
        () = keep.run(settings.walk_every()) => Ok(()),
        () = desk.run() => Ok(()),
        stopped = stop::asked() => Ok(stopped?),
    }
}
