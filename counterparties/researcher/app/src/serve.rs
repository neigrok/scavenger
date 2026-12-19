use counterparty::placing::http_broker::{HttpBroker, Token};
use counterparty::placing::ids::ClientId;
use counterparty::placing::port::Connection;
use counterparty::taking::answers::NoneKept;
use counterparty::taking::api::{Api, Config as BrokerConfig};
use counterparty::taking::desk::Desk;
use counterparty::taking::open_orders::OpenOrders;
use counterparty::taking::stop;
use llm::claude::{Claude, Config as LlmConfig};
use researcher_actions::clock::SystemClock;
use researcher_actions::orders::judge_order::JudgeOrder;
use researcher_actions::research::run_research::RunResearch;
use researcher_model::llm_researcher::LlmResearcher;

use crate::config::Settings;
use crate::error::Error;

pub async fn run(settings: &Settings) -> Result<(), Error> {
    // every setting is read before anything starts, so a missing one fails first
    let broker_token = settings.broker_token()?;
    let broker_url = settings.broker_url()?;
    let llm_key = settings.llm_key()?;

    // the researcher takes research orders with one half of the library, and places the orders serving them with the other
    let taking = Api::new(BrokerConfig {
        base: settings.broker(),
        token: broker_token.clone(),
        counterparty: settings.client(),
        title: "the researcher".to_owned(),
        description: "Finds out which things would do for what matters to someone, by what the web and the markets \
                      say, asked in orders of its own"
            .to_owned(),
    })?;
    let connection = Connection::new(broker_url, ClientId::new(settings.client()));
    let placing = HttpBroker::new(connection, Token::new(broker_token))?;

    // research chooses what is looked for at all, so it takes the strongest model and its time
    let claude = Claude::new(LlmConfig::new(
        &llm_key,
        &settings.model(),
        &settings.fallback_model(),
        "high",
        // a round has written at most some 9000 with its thinking: the rest is room, since an answer that runs away into
        // padding is given up as soon as it shows, not paid for to its last token
        32000,
    ));
    let researcher = LlmResearcher::new(Box::new(claude));

    let look = RunResearch::new(&placing, &researcher, &SystemClock);
    let orders = OpenOrders::new();
    let desk = Desk::new(&taking, &JudgeOrder, &NoneKept, &look, &orders);

    tokio::select! {
        () = desk.run() => Ok(()),
        stopped = stop::asked() => Ok(stopped?),
    }
}
