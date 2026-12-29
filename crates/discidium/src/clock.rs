use jiff::{Timestamp, ZonedDateTime};
use rune::HourCycle;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeFormat {
    #[default]
    System,
    TwelveHours,
    TwentyFourHours,
}

impl TimeFormat {
    pub const fn hours(self, system: HourCycle) -> HourCycle {
        match self {
            Self::System => system,
            Self::TwelveHours => HourCycle::H12,
            Self::TwentyFourHours => HourCycle::H24,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Today {
    now: ZonedDateTime,
    hours: HourCycle,
}

impl Today {
    pub const fn at(now: ZonedDateTime, hours: HourCycle) -> Self {
        Self { now, hours }
    }

    pub fn now(hours: HourCycle) -> Self {
        Self::at(ZonedDateTime::now(), hours)
    }

    pub fn same_labels(&self, other: &Self) -> bool {
        self.hours == other.hours
            && self.now.date() == other.now.date()
            && self.now.time_zone() == other.now.time_zone()
    }

    pub fn now_ms(&self) -> u64 {
        u64::try_from(self.now.timestamp().as_millisecond()).unwrap_or_default()
    }

    fn local(&self, at: Timestamp) -> ZonedDateTime {
        at.to_zoned_datetime(self.now.time_zone().clone())
    }

    fn sent(&self, unix_ms: u64) -> Option<ZonedDateTime> {
        let at = Timestamp::from_millisecond(i64::try_from(unix_ms).ok()?).ok()?;
        Some(self.local(at))
    }

    fn time(&self, at: &ZonedDateTime) -> String {
        at.strftime(if self.hours.is_12_hour() {
            "%-I:%M %p"
        } else {
            "%H:%M"
        })
        .to_string()
    }

    fn exact_time(&self, at: &ZonedDateTime) -> String {
        at.strftime(if self.hours.is_12_hour() {
            "%-I:%M:%S %p"
        } else {
            "%H:%M:%S"
        })
        .to_string()
    }

    pub fn clock(&self, unix_ms: u64) -> String {
        self.sent(unix_ms)
            .map(|at| self.time(&at))
            .unwrap_or_default()
    }

    fn full(at: &ZonedDateTime, clock: &str) -> String {
        format!("{} {clock}", at.strftime("%A, %B %-d, %Y"))
    }

    pub fn moment(&self, unix_ms: u64) -> Moment {
        let Some(at) = self.sent(unix_ms) else {
            return Moment::default();
        };
        let clock = self.time(&at);
        Moment {
            label: self.label_at(&at, &clock),
            full: Self::full(&at, &clock),
            clock,
        }
    }

    pub fn label(&self, unix_ms: u64) -> String {
        self.sent(unix_ms)
            .map(|at| self.label_at(&at, &self.time(&at)))
            .unwrap_or_default()
    }

    fn label_at(&self, at: &ZonedDateTime, clock: &str) -> String {
        let today = self.now.date();
        if at.date() == today {
            clock.to_owned()
        } else if today
            .yesterday()
            .is_ok_and(|yesterday| yesterday == at.date())
        {
            format!("Yesterday at {clock}")
        } else {
            format!("{} {clock}", at.strftime("%Y-%m-%d"))
        }
    }

    pub fn day(&self, unix_ms: u64) -> String {
        self.sent(unix_ms)
            .map(|at| at.strftime("%B %-d, %Y").to_string())
            .unwrap_or_default()
    }

    pub fn until(&self, unix_ms: u64) -> String {
        let clock = self.clock(unix_ms);
        self.sent(unix_ms)
            .filter(|at| at.date() != self.now.date())
            .map_or_else(
                || format!("Until {clock}"),
                |at| format!("Until {} at {clock}", at.strftime("%b %-d")),
            )
    }

    pub fn tag(&self, tag: &str) -> Option<Tag> {
        let (seconds, style) = tag.split_once(':').unwrap_or((tag, "f"));
        let at = Timestamp::from_second(seconds.parse().ok()?).ok()?;
        let local = self.local(at);
        let dated = |pattern: &str| local.strftime(pattern).to_string();
        let clock = self.time(&local);
        let full = Self::full(&local, &clock);
        let text = match style {
            "t" => clock,
            "T" => self.exact_time(&local),
            "d" => dated("%Y-%m-%d"),
            "D" => dated("%B %-d, %Y"),
            "f" => format!("{} {clock}", dated("%B %-d, %Y")),
            "F" => full.clone(),
            "s" => format!("{} {clock}", dated("%Y-%m-%d")),
            "S" => format!("{} {}", dated("%Y-%m-%d"), self.exact_time(&local)),
            "R" => relative(at.as_second() - self.now.timestamp().as_second()),
            _ => return None,
        };
        Some(Tag {
            text,
            full,
            counts_from: (style == "R").then(|| at.as_second()),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Moment {
    pub label: String,
    pub clock: String,
    pub full: String,
}

pub struct Tag {
    pub text: String,
    pub full: String,
    pub counts_from: Option<i64>,
}

pub fn age(at_ms: u64, now_ms: u64) -> String {
    let seconds = now_ms.saturating_sub(at_ms) / 1000;
    relative(i64::try_from(seconds).map_or(i64::MIN, |seconds| -seconds))
}

fn relative(seconds: i64) -> String {
    const UNITS: [(u64, u64, &str); 5] = [
        (1, 60, "a second"),
        (60, 60, "a minute"),
        (3_600, 24, "an hour"),
        (86_400, 30, "a day"),
        (30 * 86_400, 12, "a month"),
    ];
    if seconds == 0 {
        return "now".to_owned();
    }
    let away = seconds.unsigned_abs();
    let whole = |unit: u64| away / unit;
    let mut units = UNITS.into_iter();
    let (count, one) = units
        .find(|(unit, most, _)| whole(*unit) < *most)
        .map_or_else(
            || (whole(365 * 86_400).max(1), "a year"),
            |(unit, _, one)| (whole(unit), one),
        );
    let span = match (count, one.split_once(' ')) {
        (2.., Some((_, name))) => format!("{count} {name}s"),
        _ => one.to_owned(),
    };
    if seconds > 0 {
        format!("in {span}")
    } else {
        format!("{span} ago")
    }
}

#[cfg(test)]
mod tests;
