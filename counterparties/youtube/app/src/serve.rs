use counterparty::taking::answers::NoneKept;
use counterparty::taking::api::{Api, Config as BrokerConfig};
use counterparty::taking::desk::Desk;
use counterparty::taking::judge_report_order::JudgeReportOrder;
use counterparty::taking::open_orders::OpenOrders;
use counterparty::taking::stop;
use llm::claude::{Claude, Config as LlmConfig};
use youtube_actions::reports::write_report::WriteReport;
use youtube_model::llm_viewer::LlmViewer;
use youtube_ytdlp::yt_dlp::YtDlp;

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
        title: "YouTube".to_owned(),
        description:
            "Reports on things from YouTube videos: reviews, tests, owners after months of use"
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
    let viewer = LlmViewer::new(&claude);
    let youtube = YtDlp::new(&settings.yt_dlp());

    let look = WriteReport::new(&youtube, &viewer);
    let judge = JudgeReportOrder::new("reviewers and owners on YouTube");
    let orders = OpenOrders::new();
    let desk = Desk::new(&broker, &judge, &NoneKept, &look, &orders);

    tokio::select! {
        () = desk.run() => Ok(()),
        stopped = stop::asked() => Ok(stopped?),
    }
}
