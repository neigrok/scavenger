use time::Duration;
use uuid::Uuid;

pub const FIRST_SEEKER: &str = "contract-seeker-1";
pub const SECOND_SEEKER: &str = "contract-seeker-2";
pub const FIRST_FINDER: &str = "contract-finder-1";
pub const SECOND_FINDER: &str = "contract-finder-2";
pub const LATE_FINDER: &str = "contract-finder-3";
pub const SOAK_SEEKER: &str = "soak-seeker";
pub const SOAK_FINDER: &str = "soak-finder";
pub const SOAK_SCHEDULE: Uuid = Uuid::from_u128(0x50a6_0000_0000_4000_8000_0000_0000_0001);
pub const SOAK_CRON: &str = "*/10 * * * *";
pub const SOAK_FIRES_EVERY: Duration = Duration::minutes(10);
