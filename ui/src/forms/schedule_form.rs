use serde::Deserialize;
use uuid::Uuid;

use counterparty::placing::ids::ScheduleId;
use counterparty::placing::orders::{Content, InvalidContent};
use counterparty::placing::schedules::{Schedule, ScheduleTerms};

use crate::forms::answer_kind::AnswerKind;

#[derive(Deserialize)]
pub struct ScheduleFormIn {
    #[serde(default)]
    pub id: String,
    pub template: String,
    pub cron: String,
    pub active_for: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ScheduleFormError {
    #[error("The form's schedule id {0:?} isn't a schedule id: open the form again")]
    Id(String),
    #[error("Template {0}")]
    Template(#[from] InvalidContent),
}

impl ScheduleFormIn {
    pub fn new(id: ScheduleId, kind: AnswerKind) -> Self {
        Self {
            id: id.uuid().to_string(),
            template: kind.content().to_string(),
            cron: "0 9 * * *".to_string(),
            active_for: "PT1H".to_string(),
        }
    }

    pub fn with_id(self, id: ScheduleId) -> Self {
        Self {
            id: id.uuid().to_string(),
            ..self
        }
    }

    pub fn schedule_id(&self) -> Result<ScheduleId, ScheduleFormError> {
        let Ok(id) = Uuid::parse_str(&self.id) else {
            return Err(ScheduleFormError::Id(self.id.clone()));
        };

        Ok(ScheduleId::new(id))
    }

    pub fn terms(&self) -> Result<ScheduleTerms, ScheduleFormError> {
        let template = Content::typed(self.template.clone())?;

        Ok(ScheduleTerms::new(
            template,
            self.cron.trim().to_string(),
            self.active_for.trim().to_string(),
        ))
    }
}

impl From<&Schedule> for ScheduleFormIn {
    fn from(schedule: &Schedule) -> Self {
        let terms = schedule.terms();

        Self {
            id: schedule.id().uuid().to_string(),
            template: terms.template().text().to_string(),
            cron: terms.cron().to_string(),
            active_for: terms.active_for().to_string(),
        }
    }
}
