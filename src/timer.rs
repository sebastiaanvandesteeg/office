//! The timer of an agent: a task, and the moments at which the agent gets it.

use std::time::Duration;

use chrono::{DateTime, Datelike, Days, Local, NaiveDateTime, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};

use crate::office::{Shared, now};

pub const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Timer {
    pub on: bool,
    pub task: String,
    pub when: When,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum When {
    Every {
        minutes: u32,
    },
    /// Times such as "08:00" on the clock of this computer. Day 0 is Monday.
    Days {
        times: Vec<String>,
        days: Vec<u32>,
    },
}

impl Default for When {
    fn default() -> Self {
        Self::Days { times: vec!["08:00".into()], days: (0..7).collect() }
    }
}

fn time(text: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(text, "%H:%M").ok()
}

impl Timer {
    /// Checks the form. A timer that is off can be incomplete.
    pub fn check(&mut self) -> Result<(), String> {
        self.task = self.task.trim().to_string();
        if !self.on {
            return Ok(());
        }
        if self.task.is_empty() {
            return Err("Write down what the agent must do at each moment.".into());
        }
        match &mut self.when {
            When::Every { minutes: 1..=525_600 } => {}
            When::Every { .. } => return Err("Choose an interval from 1 minute to 1 year.".into()),
            When::Days { times, days } => {
                times.sort();
                times.dedup();
                days.sort_unstable();
                days.dedup();
                if times.is_empty() || times.iter().any(|t| time(t).is_none()) {
                    return Err("Fill in a time, such as 08:00.".into());
                }
                if days.is_empty() || days.iter().any(|d| *d > 6) {
                    return Err("Choose one day or more.".into());
                }
            }
        }
        Ok(())
    }

    /// The first moment after `after`, in milliseconds. None when the timer is off.
    pub fn next(&self, after: u64) -> Option<u64> {
        if !self.on {
            return None;
        }
        let after = Local.timestamp_millis_opt(i64::try_from(after).ok()?).single()?;
        u64::try_from(next(&self.when, &after)?.timestamp_millis()).ok()
    }
}

fn next<Z: TimeZone>(when: &When, after: &DateTime<Z>) -> Option<DateTime<Z>> {
    match when {
        When::Every { minutes } => {
            after.clone().checked_add_signed(chrono::Duration::minutes(i64::from(*minutes)))
        }
        When::Days { times, days } => (0..=7).find_map(|ahead| {
            let date = after.date_naive().checked_add_days(Days::new(ahead))?;
            if !days.contains(&date.weekday().num_days_from_monday()) {
                return None;
            }
            let moments = times.iter().filter_map(|t| real(&after.timezone(), date.and_time(time(t)?)));
            moments.filter(|m| m > after).min()
        }),
    }
}

/// The moment at which a clock shows this time. In spring the clock skips an hour, so a time in
/// that hour becomes one hour later.
fn real<Z: TimeZone>(zone: &Z, clock: NaiveDateTime) -> Option<DateTime<Z>> {
    let later = || zone.from_local_datetime(&(clock + chrono::Duration::hours(1))).earliest();
    zone.from_local_datetime(&clock).earliest().or_else(later)
}

/// Gives the agents their task at each moment. The first one comes after `wait`.
pub async fn keep_time(office: Shared, wait: Duration) {
    tokio::time::sleep(wait).await;
    loop {
        for (id, task) in office.due(now()) {
            if let Err(problem) = office.start_timer_task(&id, &task) {
                eprintln!("The timer of {id} did not start: {problem}");
            }
        }
        // Look at the clock often. During sleep of the computer, a long wait stands still.
        let wait = office.next_moment().map_or(u64::MAX, |next| next.saturating_sub(now()));
        let wait = Duration::from_millis(wait.clamp(50, 15_000));
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = office.timers_changed.notified() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, Timelike};

    use super::*;

    fn at(text: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(text).unwrap()
    }

    fn days(times: &[&str], days: &[u32]) -> When {
        When::Days { times: times.iter().map(ToString::to_string).collect(), days: days.to_vec() }
    }

    #[test]
    fn finds_the_next_moment_on_the_chosen_days() {
        // 22 December 2026 is a Tuesday, which is day 1.
        let now = at("2026-12-22T10:00:00+01:00");
        let all = [0, 1, 2, 3, 4, 5, 6];
        let next = |when: &When| next(when, &now).unwrap().to_rfc3339();
        assert_eq!(next(&days(&["08:00"], &all)), "2026-12-23T08:00:00+01:00");
        assert_eq!(next(&days(&["13:30", "08:00"], &all)), "2026-12-22T13:30:00+01:00");
        // A moment that is now does not count again.
        assert_eq!(next(&days(&["10:00"], &all)), "2026-12-23T10:00:00+01:00");
        assert_eq!(next(&days(&["08:00"], &[1])), "2026-12-29T08:00:00+01:00");
        assert_eq!(next(&days(&["11:00"], &[1])), "2026-12-22T11:00:00+01:00");
        assert_eq!(next(&days(&["08:00"], &[0, 4])), "2026-12-25T08:00:00+01:00");
        assert_eq!(next(&When::Every { minutes: 90 }), "2026-12-22T11:30:00+01:00");
    }

    #[test]
    fn a_daily_time_exists_on_each_day_of_the_year() {
        // This uses the zone of this computer, so it includes the days on which the clock changes.
        let when = days(&["02:30"], &[0, 1, 2, 3, 4, 5, 6]);
        let mut moment = Local.with_ymd_and_hms(2027, 1, 1, 12, 0, 0).unwrap();
        for _ in 0..365 {
            let new = next(&when, &moment).unwrap();
            assert_eq!(new.date_naive(), moment.date_naive() + Days::new(1));
            assert!((2..=3).contains(&new.hour()) && new.minute() == 30);
            moment = new;
        }
    }

    #[test]
    fn checks_the_form() {
        let timer = |when| Timer { on: true, task: "Look".into(), when };
        assert!(timer(When::default()).check().is_ok());
        assert!(timer(When::Every { minutes: 0 }).check().is_err());
        assert!(timer(days(&["25:00"], &[0])).check().is_err());
        assert!(timer(days(&[], &[0])).check().is_err());
        assert!(timer(days(&["08:00"], &[])).check().is_err());
        assert!(timer(days(&["08:00"], &[7])).check().is_err());
        assert!(Timer { task: " ".into(), ..timer(When::default()) }.check().is_err());
        // Off is always fine, and it has no next moment.
        assert!(Timer::default().check().is_ok());
        assert_eq!(Timer::default().next(0), None);
    }
}
