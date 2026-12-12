use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::batch::{Batch, Outcome, Write};
use crate::client::ClientId;
use crate::cron::Cron;
use crate::event::Event;
use crate::order::{Content, OrderId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScheduleId(Uuid);

impl ScheduleId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn value(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduleTerms {
    template: Content,
    cron: Cron,
    active_for: Duration,
}

impl ScheduleTerms {
    pub fn new(template: Content, cron: Cron, active_for: Duration) -> Self {
        Self {
            template,
            cron,
            active_for,
        }
    }

    pub fn template(&self) -> &Content {
        &self.template
    }

    pub fn cron(&self) -> &Cron {
        &self.cron
    }

    pub fn active_for(&self) -> Duration {
        self.active_for
    }

    pub fn same_as(&self, other: &ScheduleTerms) -> bool {
        self.template.canonical() == other.template.canonical()
            && self.cron.same_as(&other.cron)
            && self.active_for == other.active_for
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleState {
    Running,
    Paused,
    Ended,
}

impl ScheduleState {
    pub fn all() -> [ScheduleState; 3] {
        [
            ScheduleState::Running,
            ScheduleState::Paused,
            ScheduleState::Ended,
        ]
    }

    pub fn name(self) -> &'static str {
        match self {
            ScheduleState::Running => "running",
            ScheduleState::Paused => "paused",
            ScheduleState::Ended => "ended",
        }
    }

    pub fn from_name(name: &str) -> Option<ScheduleState> {
        ScheduleState::all().into_iter().find(|state| state.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextFire {
    At(OffsetDateTime),
    Paused,
    Never,
}

impl NextFire {
    pub fn state(self) -> ScheduleState {
        match self {
            NextFire::At(_) => ScheduleState::Running,
            NextFire::Paused => ScheduleState::Paused,
            NextFire::Never => ScheduleState::Ended,
        }
    }

    pub fn at(self) -> Option<OffsetDateTime> {
        match self {
            NextFire::At(at) => Some(at),
            NextFire::Paused | NextFire::Never => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saved {
    Created(Schedule),
    Changed(Schedule),
    Unchanged(Schedule),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    id: ScheduleId,
    seeker: ClientId,
    terms: ScheduleTerms,
    next_fire: NextFire,
    current_order: Option<OrderId>,
    last_error: Option<String>,
}

impl Schedule {
    pub fn new(
        id: ScheduleId,
        seeker: ClientId,
        terms: ScheduleTerms,
        next_fire: NextFire,
        current_order: Option<OrderId>,
        last_error: Option<String>,
    ) -> Self {
        Self {
            id,
            seeker,
            terms,
            next_fire,
            current_order,
            last_error,
        }
    }

    pub fn id(&self) -> ScheduleId {
        self.id
    }

    pub fn seeker(&self) -> &ClientId {
        &self.seeker
    }

    pub fn terms(&self) -> &ScheduleTerms {
        &self.terms
    }

    pub fn next_fire(&self) -> NextFire {
        self.next_fire
    }

    pub fn state(&self) -> ScheduleState {
        self.next_fire.state()
    }

    pub fn current_order(&self) -> Option<OrderId> {
        self.current_order
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn save(
        existing: Option<Schedule>,
        id: ScheduleId,
        seeker: &ClientId,
        terms: ScheduleTerms,
        now: OffsetDateTime,
    ) -> Result<Outcome<Saved>, ScheduleError> {
        if let Some(schedule) = &existing {
            schedule.check_owner(seeker)?;

            if schedule.terms.same_as(&terms) {
                return Ok(Outcome::new(
                    Saved::Unchanged(schedule.clone()),
                    Batch::new(),
                ));
            }

            if schedule.next_fire == NextFire::Never {
                return Err(ScheduleError::Ended(id));
            }
        }

        if terms.active_for < Duration::MINUTE {
            return Err(ScheduleError::ActiveForTooShort(terms.active_for));
        }

        let Some(next_fire_at) = terms.cron.next_after(now) else {
            return Err(ScheduleError::NeverFires(terms.cron.text().to_string()));
        };

        let Some(schedule) = existing else {
            let created = Schedule::new(
                id,
                seeker.clone(),
                terms,
                NextFire::At(next_fire_at),
                None,
                None,
            );

            let mut batch = Batch::new();
            batch.write(Write::NewSchedule(created.clone()));
            batch.record(Event::ScheduleChanged(created.clone()));

            return Ok(Outcome::new(Saved::Created(created), batch));
        };

        let next_fire = match schedule.next_fire {
            NextFire::At(_) => NextFire::At(next_fire_at),
            NextFire::Paused => NextFire::Paused,
            NextFire::Never => unreachable!("an ended schedule was refused above"),
        };
        let (changed, batch) = Schedule {
            terms,
            next_fire,
            ..schedule
        }
        .changed()
        .into_parts();

        Ok(Outcome::new(Saved::Changed(changed), batch))
    }

    pub fn pause(self, by: &ClientId) -> Result<Outcome<Schedule>, ScheduleError> {
        self.check_owner(by)?;

        match self.next_fire {
            NextFire::Paused => Ok(Outcome::new(self, Batch::new())),
            NextFire::Never => Err(ScheduleError::Ended(self.id)),
            NextFire::At(_) => Ok(Schedule {
                next_fire: NextFire::Paused,
                ..self
            }
            .changed()),
        }
    }

    pub fn resume(
        self,
        by: &ClientId,
        now: OffsetDateTime,
    ) -> Result<Outcome<Schedule>, ScheduleError> {
        self.check_owner(by)?;

        match self.next_fire {
            NextFire::At(_) => Ok(Outcome::new(self, Batch::new())),
            NextFire::Never => Err(ScheduleError::Ended(self.id)),
            NextFire::Paused => {
                let Some(next_fire_at) = self.terms.cron.next_after(now) else {
                    return Err(ScheduleError::NeverFires(
                        self.terms.cron.text().to_string(),
                    ));
                };

                Ok(Schedule {
                    next_fire: NextFire::At(next_fire_at),
                    ..self
                }
                .changed())
            }
        }
    }

    pub fn end(self, by: &ClientId) -> Result<Outcome<Schedule>, ScheduleError> {
        self.check_owner(by)?;

        match self.next_fire {
            NextFire::Never => Ok(Outcome::new(self, Batch::new())),
            NextFire::At(_) | NextFire::Paused => Ok(Schedule {
                next_fire: NextFire::Never,
                ..self
            }
            .changed()),
        }
    }

    fn check_owner(&self, by: &ClientId) -> Result<(), ScheduleError> {
        if &self.seeker != by {
            return Err(ScheduleError::NotOwner {
                id: self.id,
                seeker: self.seeker.clone(),
            });
        }

        Ok(())
    }

    fn changed(self) -> Outcome<Schedule> {
        let mut batch = Batch::new();
        batch.write(Write::ChangedSchedule(self.clone()));
        batch.record(Event::ScheduleChanged(self.clone()));

        Outcome::new(self, batch)
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ScheduleError {
    #[error("schedule {} belongs to {}", .id.value(), .seeker.as_str())]
    NotOwner { id: ScheduleId, seeker: ClientId },
    #[error("schedule {} has ended, and an ended schedule never changes", .0.value())]
    Ended(ScheduleId),
    #[error("active_for must be at least 1 minute, not {} seconds", .0.whole_seconds())]
    ActiveForTooShort(Duration),
    #[error("cron {0:?} never fires: no date matches it")]
    NeverFires(String),
}

#[cfg(test)]
mod tests {
    use time::Duration;
    use time::macros::datetime;
    use uuid::Uuid;

    use super::{NextFire, Saved, Schedule, ScheduleError, ScheduleId, ScheduleTerms};
    use crate::batch::{Batch, Outcome, Write};
    use crate::client::ClientId;
    use crate::cron::Cron;
    use crate::event::Event;
    use crate::order::Content;

    fn terms(cron: &str, active_for: Duration) -> ScheduleTerms {
        ScheduleTerms::new(
            Content::new(
                r#"{ "want": "Camry" }"#.to_string(),
                r#"{"want":"Camry"}"#.to_string(),
            ),
            Cron::parse(cron).unwrap(),
            active_for,
        )
    }

    fn created(id: ScheduleId, seeker: &ClientId) -> Schedule {
        let hourly = terms("0 * * * *", Duration::hours(3));
        let saved =
            Schedule::save(None, id, seeker, hourly, datetime!(2026-01-01 9:10 UTC)).unwrap();

        match saved.into_parts().0 {
            Saved::Created(schedule) => schedule,
            Saved::Changed(_) | Saved::Unchanged(_) => unreachable!("a new id creates"),
        }
    }

    fn changes(outcome: &Outcome<Schedule>) -> (NextFire, usize) {
        (outcome.value().next_fire(), outcome.batch().events().len())
    }

    #[test]
    fn a_schedule_is_created_then_changed_only_by_its_seeker_and_an_ended_one_takes_only_its_repeat()
     {
        let john = ClientId::new("john-seeker".to_string());
        let jane = ClientId::new("jane-seeker".to_string());
        let id = ScheduleId::new(Uuid::from_u128(1));
        let save = |existing: &Schedule, seeker: &ClientId, terms: ScheduleTerms| {
            Schedule::save(
                Some(existing.clone()),
                id,
                seeker,
                terms,
                datetime!(2026-01-01 9:20 UTC),
            )
        };

        let hourly = created(id, &john);
        let by_another = save(&hourly, &jane, terms("0 * * * *", Duration::hours(3)));
        let repeated = save(
            &hourly,
            &john,
            terms("0  *  *  *  *", Duration::minutes(180)),
        );
        let too_short = save(&hourly, &john, terms("0 9 * * *", Duration::seconds(59)));
        let impossible = save(&hourly, &john, terms("0 0 30 2 *", Duration::hours(1)));
        let daily = save(&hourly, &john, terms("0 9 * * *", Duration::days(1))).unwrap();

        let ended = hourly.clone().end(&john).unwrap().into_parts().0;
        let ended_repeat = save(&ended, &john, terms("0 * * * *", Duration::hours(3)));
        let ended_change = save(&ended, &john, terms("0 9 * * *", Duration::days(1)));

        assert_eq!(
            hourly.next_fire(),
            NextFire::At(datetime!(2026-01-01 10:00 UTC))
        );
        assert_eq!(
            by_another,
            Err(ScheduleError::NotOwner {
                id,
                seeker: john.clone()
            })
        );
        assert_eq!(
            repeated,
            Ok(Outcome::new(
                Saved::Unchanged(hourly.clone()),
                Default::default()
            ))
        );
        assert_eq!(
            too_short,
            Err(ScheduleError::ActiveForTooShort(Duration::seconds(59)))
        );
        assert_eq!(
            impossible,
            Err(ScheduleError::NeverFires("0 0 30 2 *".to_string()))
        );
        let Saved::Changed(changed) = daily.value() else {
            panic!("other terms change the schedule");
        };
        assert_eq!(
            changed.next_fire(),
            NextFire::At(datetime!(2026-01-02 9:00 UTC))
        );
        assert_eq!(
            daily.batch().writes(),
            [Write::ChangedSchedule(changed.clone())]
        );
        assert_eq!(
            daily.batch().events(),
            [Event::ScheduleChanged(changed.clone())]
        );
        assert_eq!(
            ended_repeat,
            Ok(Outcome::new(Saved::Unchanged(ended), Batch::new()))
        );
        assert_eq!(ended_change, Err(ScheduleError::Ended(id)));
    }

    #[test]
    fn a_paused_schedule_resumes_from_the_next_fire_time_and_an_ended_one_never_runs_again() {
        let john = ClientId::new("john-seeker".to_string());
        let id = ScheduleId::new(Uuid::from_u128(1));
        let running = created(id, &john);

        let paused = running.pause(&john).unwrap();
        let paused_again = paused.value().clone().pause(&john).unwrap();
        let resumed =
            paused.value().clone().resume(&john, datetime!(2026-01-01 12:30 UTC)).unwrap();
        let resumed_again =
            resumed.value().clone().resume(&john, datetime!(2026-01-01 12:40 UTC)).unwrap();
        let ended = paused.value().clone().end(&john).unwrap();
        let ended_again = ended.value().clone().end(&john).unwrap();
        let ended_pause = ended.value().clone().pause(&john);
        let ended_resume = ended.value().clone().resume(&john, datetime!(2026-01-01 12:40 UTC));

        let steps = [
            &paused,
            &paused_again,
            &resumed,
            &resumed_again,
            &ended,
            &ended_again,
        ];
        assert_eq!(
            steps.map(changes),
            [
                (NextFire::Paused, 1),
                (NextFire::Paused, 0),
                (NextFire::At(datetime!(2026-01-01 13:00 UTC)), 1),
                (NextFire::At(datetime!(2026-01-01 13:00 UTC)), 0),
                (NextFire::Never, 1),
                (NextFire::Never, 0),
            ]
        );
        assert_eq!(
            [ended_pause, ended_resume],
            [Err(ScheduleError::Ended(id)), Err(ScheduleError::Ended(id))]
        );
    }
}
