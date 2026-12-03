//! UTC instants and civil dates used by every host and by the test clock.
use crate::{Error, Result, storage::Store};
use chrono::{
    DateTime, Duration, FixedOffset, NaiveDate, NaiveDateTime, Offset, TimeZone, Timelike, Utc,
};
use chrono_tz::Tz;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

pub const MINUTE_MS: i64 = 60_000;
pub const HOUR_MS: i64 = 60 * MINUTE_MS;

#[derive(Clone)]
pub struct CivilZone {
    iana: Option<Tz>,
    offset: FixedOffset,
}

pub fn is_iana_zone(name: &str) -> bool {
    name.parse::<Tz>().is_ok()
}

impl CivilZone {
    pub(crate) fn new(name: &str, offset_minutes: i64) -> Result<Self> {
        let seconds = i32::try_from(offset_minutes.saturating_mul(60))
            .map_err(|_| Error::Invalid("timezone offset"))?;
        Ok(Self {
            iana: name.parse().ok(),
            offset: FixedOffset::east_opt(seconds).ok_or(Error::Invalid("timezone offset"))?,
        })
    }

    pub fn name(&self) -> &str {
        self.iana.map_or("configured-offset", Tz::name)
    }

    fn local(&self, utc_ms: i64) -> Result<(NaiveDateTime, i64)> {
        let utc = DateTime::<Utc>::from_timestamp_millis(utc_ms)
            .ok_or(Error::Invalid("calendar instant"))?;
        if let Some(zone) = self.iana {
            let local = utc.with_timezone(&zone);
            Ok((
                local.naive_local(),
                i64::from(local.offset().fix().local_minus_utc() / 60),
            ))
        } else {
            Ok((
                utc.with_timezone(&self.offset).naive_local(),
                i64::from(self.offset.local_minus_utc() / 60),
            ))
        }
    }

    pub fn at(&self, utc_ms: i64) -> Result<TimeContext> {
        let (local, offset) = self.local(utc_ms)?;
        let date = local.date();
        let minute = local.hour() * 60 + local.minute();
        let day_period = match local.hour() {
            0..=5 => "凌晨",
            6..=10 => "上午",
            11..=13 => "中午",
            14..=17 => "下午",
            _ => "晚上",
        };
        let days = date
            .signed_duration_since(DateTime::<Utc>::UNIX_EPOCH.date_naive())
            .num_days();
        Ok(TimeContext {
            utc_ms,
            local_date: date.to_string(),
            local_time: local.time().format("%H:%M:%S").to_string(),
            weekday: local.format("%A").to_string(),
            day_period,
            local_minute: i64::from(minute),
            day: days,
            yesterday: date
                .pred_opt()
                .ok_or(Error::Invalid("calendar date"))?
                .to_string(),
            tomorrow: date
                .succ_opt()
                .ok_or(Error::Invalid("calendar date"))?
                .to_string(),
            zone: self.name().to_string(),
            utc_offset_minutes: offset,
        })
    }

    /// UTC bounds are independently resolved for both midnights. A civil day
    /// can have 23 or 25 hours, and some zones have skipped a whole date.
    pub fn day_span(&self, day: i64) -> Result<(i64, i64)> {
        let delta = Duration::try_days(day).ok_or(Error::Invalid("calendar day"))?;
        let date = DateTime::<Utc>::UNIX_EPOCH
            .date_naive()
            .checked_add_signed(delta)
            .ok_or(Error::Invalid("calendar day"))?;
        let end = date.succ_opt().ok_or(Error::Invalid("calendar day"))?;
        Ok((self.midnight(date)?, self.midnight(end)?))
    }

    fn midnight(&self, date: NaiveDate) -> Result<i64> {
        let midnight = date
            .and_hms_opt(0, 0, 0)
            .ok_or(Error::Invalid("calendar date"))?;
        if let Some(zone) = self.iana {
            for minute in 0..=1440 {
                let local = midnight
                    .checked_add_signed(Duration::minutes(minute))
                    .ok_or(Error::Invalid("calendar date"))?;
                if let Some(instant) = zone.from_local_datetime(&local).earliest() {
                    return Ok(instant.timestamp_millis());
                }
            }
            return Err(Error::Invalid("calendar date"));
        }
        self.offset
            .from_local_datetime(&midnight)
            .single()
            .map(|instant| instant.timestamp_millis())
            .ok_or(Error::Invalid("calendar date"))
    }
}

#[derive(Debug, Serialize)]
pub struct TimeContext {
    pub utc_ms: i64,
    pub local_date: String,
    pub local_time: String,
    pub weekday: String,
    pub day_period: &'static str,
    pub local_minute: i64,
    /// Civil day number, relative to 1970-01-01.
    pub day: i64,
    pub yesterday: String,
    pub tomorrow: String,
    pub zone: String,
    pub utc_offset_minutes: i64,
}

impl Store {
    pub(crate) fn device_zone(&self, fallback_offset: i64) -> Result<CivilZone> {
        let stored: Option<(i64, String)> = self
            .conn
            .query_row(
                "SELECT offset_minutes,zone_name FROM companion_device_clock WHERE id=1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match stored {
            Some((offset, name)) => CivilZone::new(&name, offset),
            None => CivilZone::new("", fallback_offset),
        }
    }

    pub fn remember_iana_timezone(&self, name: &str) -> Result<()> {
        if !is_iana_zone(name) {
            return Err(Error::Invalid("device timezone"));
        }
        let current = CivilZone::new(name, 0)?.at(crate::chat::now_ms())?;
        self.remember_device_clock(current.utc_offset_minutes, name)
    }

    pub(crate) fn device_time_context(&self, persona: &str, now: i64) -> Result<TimeContext> {
        self.device_zone(self.companion_preferences(persona)?.timezone_offset_minutes)?
            .at(now)
    }

    pub(crate) fn life_zone(&self, persona: &str) -> Result<CivilZone> {
        let prefs = self.companion_preferences(persona)?;
        let stored: Option<(String, i64)> = self.conn.query_row(
            "SELECT zone_name,zone_offset_minutes FROM companion_rhythm WHERE persona_id=?1 AND host_device_id<>?2",
            params![persona, self.device_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional()?;
        if let Some((name, offset)) = stored {
            return CivilZone::new(&name, offset);
        }
        match prefs.life_timezone {
            Some(name) => CivilZone::new(&name, prefs.timezone_offset_minutes),
            None => self.device_zone(prefs.timezone_offset_minutes),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_day_uses_dst_boundaries_and_keeps_utc_elapsed() {
        let zone = CivilZone::new("America/New_York", 0).unwrap();
        for (iso, hours) in [("2026-03-08T12:00:00Z", 23), ("2026-11-01T12:00:00Z", 25)] {
            let instant = DateTime::parse_from_rfc3339(iso)
                .unwrap()
                .timestamp_millis();
            let context = zone.at(instant).unwrap();
            let (start, end) = zone.day_span(context.day).unwrap();
            assert!(start <= instant && instant < end);
            assert_eq!(end - start, hours * HOUR_MS);
        }
        let sample = DateTime::parse_from_rfc3339("2026-12-31T18:00:00Z")
            .unwrap()
            .timestamp_millis();
        let context = CivilZone::new("Asia/Shanghai", 0)
            .unwrap()
            .at(sample)
            .unwrap();
        assert_eq!(
            (context.yesterday.as_str(), context.local_date.as_str()),
            ("2026-12-31", "2027-01-01")
        );
    }
}
