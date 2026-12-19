use std::sync::Arc;

use counterparty::taking::desk::Desk;
use counterparty::taking::open_orders::OpenOrders;
use counterparty::taking::stop;
use llm::claude::{Claude, Config as LlmConfig};
use llm::remembering::Remembering;
use operator::Operator;
use operator::maintenance::MaintenanceOperator;
use telegram_account::account::{Api, TelegramAccount};
use telegram_actions::ads::keep_reading::KeepReading;
use telegram_actions::orders::judge_order::JudgeOrder;
use telegram_actions::orders::look_for_order::LookForOrder;
use telegram_reader::ad_reader::LlmAdReader;
use telegram_reader::order_reader::LlmOrderReader;
use telegram_store::Database;
use tokio::sync::{mpsc, watch};

use crate::config::Settings;
use crate::error::Error;
use crate::mirror::Mirror;

pub async fn run(settings: &Settings) -> Result<(), Error> {
    // every setting is read before the account signs in, so a missing one fails before anyone is asked anything
    let chats = settings.chats()?;
    let broker_token = settings.broker_token()?;
    let llm_key = settings.llm_key()?;
    let api = Api::new(settings.api_id()?, &settings.api_hash()?);

    let database = Database::open(&settings.database()).await?;

    let operator =
        MaintenanceOperator::new(&settings.maintenance(), &broker_token)?.with_commands(&[
            (
                "status",
                "the account, the chats mirrored and the orders answered",
            ),
            ("search", "the mirrored posts that say the words after it"),
            ("sign_out", "signs the account out, to sign it in anew"),
        ]);
    let operator = Arc::new(operator);
    let (said_by_operator, said) = mpsc::channel(16);
    let listening = Arc::clone(&operator);
    tokio::spawn(async move { listening.listen(said_by_operator).await });

    let account = TelegramAccount::open(api, &settings.session()).await?;
    let (changed, changes) = mpsc::channel(256);

    let usernames =
        chats.iter().map(|chat| format!("@{}", chat.trim_start_matches('@'))).collect::<Vec<_>>();
    let broker = counterparty::taking::api::Api::new(counterparty::taking::api::Config {
        base: settings.broker(),
        token: broker_token.clone(),
        counterparty: settings.client(),
        title: "Telegram".to_owned(),
        description: format!(
            "Things for sale in the Telegram chats {}",
            usernames.join(", ")
        ),
    })?;

    let ad_reader = LlmAdReader::new(Box::new(Claude::new(LlmConfig::new(
        &llm_key,
        &settings.ad_model(),
        &settings.fallback_model(),
        "low",
        16_000,
    ))));
    let order_model = Claude::new(LlmConfig::new(
        &llm_key,
        &settings.order_model(),
        &settings.fallback_model(),
        "high",
        16_000,
    ));
    let remembered_answers = database.remembered_answers(&order_model.model_and_effort());
    let order_reader = LlmOrderReader::new(
        Remembering::new(Box::new(order_model), Box::new(remembered_answers)),
        &settings.region(),
    );

    let chat_store = database.chats();
    let posts = database.posts();
    let ads = database.ads();
    let answers = database.answers();

    let news = watch::Sender::new(());
    let horizon = time::Duration::days(i64::from(settings.horizon_days()));
    let reach = time::Duration::days(i64::from(settings.market_days()));
    let reading = KeepReading::new(&posts, &ads, &ad_reader, horizon.max(reach), &news);

    let judge = JudgeOrder::new(&order_reader, &chat_store);
    let look = LookForOrder::new(&account, &posts, &ads, &chat_store, horizon, reach, &news);
    let orders = OpenOrders::new();
    let desk = Desk::new(&broker, &judge, &answers, &look, &orders);

    let mut mirror = Mirror::new(
        &account,
        &*operator,
        &posts,
        &chat_store,
        &orders,
        chats,
        changed,
    );
    mirror.sign_in().await?;

    tokio::select! {
        () = mirror.run(changes, said) => {}
        () = reading.run() => {}
        () = desk.run() => {}
        stopped = stop::asked() => stopped?,
    }

    operator.tell("The Telegram counterparty stopped.").await?;

    Ok(())
}
