use std::path::PathBuf;

use clap::Parser;

#[derive(Clone, Debug, Parser)]
pub struct Config {
    #[arg(long, env = "BROKER_URL", default_value = "http://127.0.0.1:8080")]
    pub broker: String,
    #[arg(long, env = "BROKER_TOKEN")]
    pub token: String,
    #[arg(long, env = "CARSWITCH_FINDER", default_value = "carswitch")]
    pub finder: String,
    #[arg(long, env = "CARSWITCH_TITLE", default_value = "CarSwitch")]
    pub title: String,
    #[arg(
        long,
        env = "CARSWITCH_DATABASE",
        default_value = "data/answers.sqlite"
    )]
    pub database: String,
    #[arg(long, env = "CARSWITCH_SOLVER_KEY")]
    pub solver: Option<String>,
    #[arg(long, env = "CARSWITCH_CHROME")]
    pub chrome: Option<PathBuf>,
    #[arg(long, env = "CARSWITCH_HEADLESS", default_value_t = true)]
    pub headless: bool,
    #[arg(long, env = "CARSWITCH_LLM_KEY")]
    pub llm_key: String,
    #[arg(long, env = "CARSWITCH_LLM_MODEL", default_value = "claude-opus-5-5")]
    pub llm_model: String,
    #[arg(
        long,
        env = "CARSWITCH_LLM_FALLBACK",
        default_value = "claude-sonnet-5-5"
    )]
    pub llm_fallback: String,
    #[arg(long, env = "CARSWITCH_LATEST_EVERY", default_value_t = 300)]
    pub latest_every: u64,
    #[arg(long, env = "CARSWITCH_HOT_EVERY", default_value_t = 1800)]
    pub hot_every: u64,
    #[arg(long, env = "CARSWITCH_WALK_EVERY", default_value_t = 86_400)]
    pub walk_every: u64,
}
