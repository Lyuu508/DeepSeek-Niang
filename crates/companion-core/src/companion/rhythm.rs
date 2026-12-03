//! Persisted virtual sleep and energy. Model decisions enter through validated actions.
use super::{
    CompanionPreferences, MEMBERS, stable_id,
    time::{HOUR_MS, MINUTE_MS},
};
use crate::{Result, storage::Store};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const MAX_ENERGY: i64 = 100_000;
const CHAT_BREAK_MS: i64 = 2 * MINUTE_MS;

#[derive(Debug, Copy, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SleepPreference {
    Early,
    #[default]
    Regular,
    NightOwl,
    Flexible,
    Nap,
}

impl SleepPreference {
    fn bedtime_minute(self) -> i64 {
        match self {
            Self::Early => 21 * 60,
            Self::Regular | Self::Nap => 23 * 60,
            Self::Flexible => 0,
            Self::NightOwl => 2 * 60 + 30,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SleepKind {
    Night,
    Nap,
}

impl SleepKind {
    fn value(self) -> &'static str {
        match self {
            Self::Night => "night",
            Self::Nap => "nap",
        }
    }
}

#[derive(Debug)]
struct Rhythm {
    advanced_at: i64,
    awake_since: i64,
    energy: i64,
    debt: i64,
    next_decision: i64,
}

#[derive(Debug, Serialize)]
struct Sleep {
    id: String,
    kind: String,
    started_at_ms: i64,
    expected_end_at_ms: i64,
    ended_at_ms: Option<i64>,
    recorded_at_ms: i64,
    end_reason: Option<String>,
    chat_interruption_at_ms: Option<i64>,
}

const SLEEP_COLUMNS: &str = "id,kind,started_at_ms,expected_end_at_ms,ended_at_ms,recorded_at_ms,end_reason,chat_interruption_at_ms";

fn read_sleep(row: &Row<'_>) -> rusqlite::Result<Sleep> {
    Ok(Sleep {
        id: row.get(0)?,
        kind: row.get(1)?,
        started_at_ms: row.get(2)?,
        expected_end_at_ms: row.get(3)?,
        ended_at_ms: row.get(4)?,
        recorded_at_ms: row.get(5)?,
        end_reason: row.get(6)?,
        chat_interruption_at_ms: row.get(7)?,
    })
}

impl Sleep {
    fn slept_between(&self, start: i64, end: i64) -> i64 {
        let span = end.saturating_sub(start).max(0);
        let interrupted = self.chat_interruption_at_ms.map_or(0, |at| {
            end.min(at + CHAT_BREAK_MS)
                .saturating_sub(start.max(at))
                .max(0)
        });
        span.saturating_sub(interrupted)
    }
}

fn read_rhythm(db: &Connection, persona: &str) -> Result<Option<Rhythm>> {
    Ok(db
        .query_row(
            "SELECT advanced_at_ms,awake_since_ms,energy_milli,sleep_debt_ms,next_decision_at_ms
         FROM companion_rhythm WHERE persona_id=?1",
            [persona],
            |row| {
                Ok(Rhythm {
                    advanced_at: row.get(0)?,
                    awake_since: row.get(1)?,
                    energy: row.get(2)?,
                    debt: row.get(3)?,
                    next_decision: row.get(4)?,
                })
            },
        )
        .optional()?)
}

fn current_sleep(db: &Connection, persona: &str) -> Result<Option<Sleep>> {
    Ok(db.query_row(
        &format!("SELECT {SLEEP_COLUMNS} FROM companion_sleep WHERE persona_id=?1 AND ended_at_ms IS NULL"),
        [persona],
        read_sleep,
    ).optional()?)
}

fn energy_change(elapsed: i64, rate_per_minute: i64) -> i64 {
    elapsed.clamp(0, 48 * HOUR_MS) * rate_per_minute / MINUTE_MS
}

fn wake_energy(energy: i64, elapsed: i64, activity: &str) -> i64 {
    let rate = match activity {
        "rest" => 130,
        "study" | "create" | "organize" => -95,
        "read" | "video" | "interest" => -72,
        _ => -55,
    };
    (energy + energy_change(elapsed, rate)).clamp(0, MAX_ENERGY)
}

fn should_rest(
    state: &Rhythm,
    minute: i64,
    prefs: &CompanionPreferences,
    follows_bedtime: bool,
    awake_today: i64,
) -> Option<SleepKind> {
    let awake = state.advanced_at.saturating_sub(state.awake_since);
    let bedtime = prefs.sleep_preference.bedtime_minute();
    let night_window = (minute - bedtime).rem_euclid(1440) < 5 * 60;
    if awake >= 21 * HOUR_MS
        || (awake >= 9 * HOUR_MS && state.energy <= 16_000)
        || (awake_today >= 13 * HOUR_MS
            && awake >= 8 * HOUR_MS
            && night_window
            && state.energy <= 54_000)
        || (follows_bedtime && awake >= 10 * HOUR_MS && state.energy <= 66_000)
    {
        Some(SleepKind::Night)
    } else if (11 * 60..17 * 60).contains(&minute)
        && awake >= 5 * HOUR_MS
        && state.energy
            <= if prefs.sleep_preference == SleepPreference::Nap {
                44_000
            } else {
                32_000
            }
    {
        Some(SleepKind::Nap)
    } else {
        None
    }
}

impl Store {
    /// Advance a single persona. A restart can infer a scheduled wake from
    /// elapsed time, while unfinished tools and the ordinary activity ledger
    /// still follow the existing checkpoint recovery rules.
    pub(crate) fn advance_rhythm(
        &mut self,
        persona: &str,
        prefs: &CompanionPreferences,
        observed: i64,
        gap: bool,
    ) -> Result<bool> {
        let mut state = read_rhythm(&self.conn, persona)?.unwrap_or(Rhythm {
            advanced_at: observed,
            awake_since: observed,
            energy: 76_000,
            debt: 0,
            next_decision: 0,
        });
        let now = observed.max(state.advanced_at);
        let zone = self.life_zone(persona)?.at(now)?;
        let previous = state.advanced_at;
        let mut sleep = current_sleep(&self.conn, persona)?;
        let activity: Option<String> = self
            .conn
            .query_row(
                "SELECT kind FROM companion_activities WHERE persona_id=?1 AND state='running'",
                [persona],
                |row| row.get(0),
            )
            .optional()?;
        let user_message: Option<i64> = if let Some(session) = &sleep
            && !gap
            && session.chat_interruption_at_ms.is_none()
            && now < session.expected_end_at_ms
        {
            self.conn.query_row(
                &format!("SELECT min(m.created_at_ms) FROM messages m JOIN conversation_personas c ON c.conversation_id=m.conversation_id
                          WHERE c.persona_id IN ({MEMBERS}) AND m.role='user' AND m.is_deleted=0
                          AND m.created_at_ms>?2 AND m.created_at_ms<=?3"),
                params![persona, session.started_at_ms, now], |row| row.get(0),
            )?
        } else {
            None
        };
        let tx = self.conn.transaction()?;
        if let Some(at) = user_message
            && let Some(session) = sleep.as_mut()
        {
            session.chat_interruption_at_ms = Some(at);
            session.expected_end_at_ms += CHAT_BREAK_MS;
            tx.execute(
                "UPDATE companion_sleep SET chat_interruption_at_ms=?2,expected_end_at_ms=?3 WHERE id=?1",
                params![session.id, at, session.expected_end_at_ms],
            )?;
        }
        if let Some(session) = &sleep {
            let end = if prefs.life_enabled {
                now.min(session.expected_end_at_ms)
            } else {
                now
            };
            let gained = energy_change(
                session.slept_between(previous.max(session.started_at_ms), end),
                174,
            );
            state.energy = (state.energy + gained).min(MAX_ENERGY);
            if now >= session.expected_end_at_ms || !prefs.life_enabled {
                let reason = if now >= session.expected_end_at_ms {
                    if gap { "inferred" } else { "scheduled" }
                } else {
                    "disabled"
                };
                let end = end.min(session.expected_end_at_ms);
                let slept = session.slept_between(session.started_at_ms, end);
                let target = if session.kind == "night" {
                    8 * HOUR_MS
                } else {
                    0
                };
                state.debt = (state.debt + target - slept).clamp(0, 24 * HOUR_MS);
                state.awake_since = end;
                state.energy = wake_energy(state.energy, now.saturating_sub(end), "wait");
                tx.execute(
                    "UPDATE companion_sleep SET ended_at_ms=?2,recorded_at_ms=?3,end_reason=?4 WHERE id=?1",
                    params![session.id, end, now, reason],
                )?;
                if reason == "scheduled" {
                    super::life::record_wake_event(
                        &tx,
                        persona,
                        &self.device_id,
                        &session.id,
                        slept,
                        end,
                        prefs.proactive_enabled && prefs.proactive_model_enabled,
                    )?;
                }
                sleep = None;
            }
        } else {
            let kind = if gap {
                "wait"
            } else {
                activity.as_deref().unwrap_or("wait")
            };
            state.energy = wake_energy(state.energy, now.saturating_sub(previous), kind);
        }
        tx.execute(
            "INSERT INTO companion_rhythm(persona_id,host_device_id,advanced_at_ms,awake_since_ms,energy_milli,sleep_debt_ms,zone_name,zone_offset_minutes)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(persona_id) DO UPDATE SET advanced_at_ms=excluded.advanced_at_ms,
              awake_since_ms=excluded.awake_since_ms,energy_milli=excluded.energy_milli,sleep_debt_ms=excluded.sleep_debt_ms,
              zone_name=excluded.zone_name,zone_offset_minutes=excluded.zone_offset_minutes",
            params![persona, self.device_id, now, state.awake_since, state.energy, state.debt, zone.zone, zone.utc_offset_minutes],
        )?;
        tx.commit()?;
        Ok(sleep.is_some())
    }

    /// Look only at explicit first-person statements supplied in actual chats.
    pub(super) fn recent_schedule_note(&self, persona: &str, now: i64) -> Result<Option<String>> {
        if !self.companion_preferences(persona)?.consider_user_schedule {
            return Ok(None);
        }
        let mut query = self.conn.prepare(&format!(
            "SELECT m.content FROM messages m JOIN conversation_personas c ON c.conversation_id=m.conversation_id
             WHERE c.persona_id IN ({MEMBERS}) AND m.role='user' AND m.is_deleted=0
             AND m.created_at_ms BETWEEN ?2-?3 AND ?2 ORDER BY m.created_at_ms DESC LIMIT 8"
        ))?;
        let recent = query.query_map(params![persona, now, 2 * HOUR_MS], |row| {
            row.get::<_, String>(0)
        })?;
        for line in recent {
            let line = line?;
            let statement = line.trim().trim_end_matches(['。', '！', '!', '.']);
            if matches!(
                statement,
                "我准备睡觉了"
                    | "我要睡觉了"
                    | "我先去睡了"
                    | "我起床了"
                    | "我刚起床"
                    | "我明天需要早起"
                    | "我今天想晚点睡"
                    | "我今天要上班"
                    | "我今天休息"
                    | "我昨晚很晚才睡"
            ) {
                return Ok(Some(statement.to_owned()));
            }
        }
        Ok(None)
    }

    pub(super) fn recommended_sleep(
        &self,
        persona: &str,
        prefs: &CompanionPreferences,
        now: i64,
    ) -> Result<Option<SleepKind>> {
        let Some(state) = read_rhythm(&self.conn, persona)? else {
            return Ok(None);
        };
        let follows_bedtime = self
            .recent_schedule_note(persona, now)?
            .is_some_and(|line| line.contains('睡') && !line.contains("晚点"));
        let clock = self.life_zone(persona)?.at(now)?;
        let night_wake: Option<i64> = self.conn.query_row(
            "SELECT max(ended_at_ms) FROM companion_sleep WHERE persona_id=?1 AND kind='night' AND end_reason<>'disabled'",
            [persona], |row| row.get(0),
        )?;
        let awake_today = now.saturating_sub(night_wake.unwrap_or(state.awake_since));
        Ok(should_rest(
            &state,
            clock.local_minute,
            prefs,
            follows_bedtime,
            awake_today,
        ))
    }

    pub(super) fn needs_rest(&self, persona: &str) -> Result<bool> {
        Ok(read_rhythm(&self.conn, persona)?.is_some_and(|state| {
            state.advanced_at.saturating_sub(state.awake_since) >= 21 * HOUR_MS
                || state.energy <= 16_000
        }))
    }

    pub(super) fn begin_sleep(
        &mut self,
        persona: &str,
        prefs: &CompanionPreferences,
        kind: SleepKind,
        now: i64,
    ) -> Result<bool> {
        self.require_life_authority(persona)?;
        let Some(state) = read_rhythm(&self.conn, persona)? else {
            return Ok(false);
        };
        let now = state.advanced_at.max(now);
        let awake = now.saturating_sub(state.awake_since);
        let suitable = match kind {
            SleepKind::Night => awake >= 8 * HOUR_MS,
            SleepKind::Nap => awake >= 3 * HOUR_MS,
        };
        let activity_running: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM companion_activities WHERE persona_id=?1 AND state IN ('queued','running'))",
            [persona], |r| r.get(0),
        )?;
        if !prefs.life_enabled
            || !suitable
            || activity_running
            || current_sleep(&self.conn, persona)?.is_some()
        {
            return Ok(false);
        }
        let id = stable_id("sleep", &format!("{persona}/{now}"));
        let jitter = i64::from(id.as_bytes()[0]) % 35 - 17;
        let minutes = match kind {
            SleepKind::Night => {
                let base = match prefs.sleep_preference {
                    SleepPreference::Early => 460,
                    SleepPreference::NightOwl => 500,
                    _ => 480,
                };
                (base + state.debt / (4 * MINUTE_MS) + jitter).clamp(420, 600)
            }
            SleepKind::Nap => (30 + state.debt / (12 * MINUTE_MS) + jitter / 2).clamp(20, 65),
        };
        Ok(self.conn.execute(
            "INSERT OR IGNORE INTO companion_sleep(id,persona_id,host_device_id,kind,started_at_ms,expected_end_at_ms,recorded_at_ms)
             VALUES(?1,?2,?3,?4,?5,?6,?5)",
            params![id, persona, self.device_id, kind.value(), now, now + minutes * MINUTE_MS],
        )? == 1)
    }

    pub(super) fn decision_due(&self, persona: &str, now: i64) -> Result<bool> {
        Ok(read_rhythm(&self.conn, persona)?.is_some_and(|state| state.next_decision <= now))
    }

    pub(super) fn next_life_decision(&self, persona: &str, when: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE companion_rhythm SET next_decision_at_ms=max(next_decision_at_ms,?2) WHERE persona_id=?1 AND host_device_id=?3",
            params![persona, when, self.device_id],
        )?;
        Ok(())
    }

    pub(crate) fn is_virtually_asleep(&self, persona: &str) -> Result<bool> {
        Ok(current_sleep(&self.conn, persona)?.is_some())
    }

    pub fn rhythm_snapshot(&self, persona: &str, now: i64) -> Result<Value> {
        crate::persona::owner_exists(&self.conn, persona, &self.profile_id)?;
        let zone = self.life_zone(persona)?;
        let local = zone.at(now)?;
        let mut query = self.conn.prepare(&format!(
            "SELECT {SLEEP_COLUMNS} FROM companion_sleep WHERE persona_id IN ({MEMBERS})
             ORDER BY started_at_ms DESC,id LIMIT 7",
        ))?;
        let history = query
            .query_map([persona], read_sleep)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let Some(state) = read_rhythm(&self.conn, persona)? else {
            return Ok(json!({"time": local, "phase":"unstarted", "history":history}));
        };
        let active = current_sleep(&self.conn, persona)?;
        let last = history.iter().find(|sleep| sleep.ended_at_ms.is_some());
        let awake_ms = if active.is_some() {
            0
        } else {
            state.advanced_at.saturating_sub(state.awake_since)
        };
        let sleep_ms = active
            .as_ref()
            .map(|s| s.slept_between(s.started_at_ms, state.advanced_at));
        let brief = active
            .as_ref()
            .and_then(|s| s.chat_interruption_at_ms)
            .is_some_and(|at| state.advanced_at < at + CHAT_BREAK_MS);
        let phase = if brief {
            "briefly_awake"
        } else if active.is_some() {
            "sleeping"
        } else {
            "awake"
        };
        let fatigue = (100 - state.energy / 1000 + state.debt / HOUR_MS).clamp(0, 100);
        let drowsiness = (fatigue / 2 + awake_ms / HOUR_MS * 3).clamp(0, 100);
        let last_duration = last.and_then(|s| {
            s.ended_at_ms
                .map(|end| s.slept_between(s.started_at_ms, end))
        });
        let (day_start, _) = zone.day_span(local.day)?;
        let last_wake = last
            .filter(|s| s.end_reason.as_deref() != Some("disabled"))
            .and_then(|s| s.ended_at_ms);
        Ok(json!({
            "time": local, "as_of_ms":state.advanced_at, "phase":phase,
            "energy": state.energy / 1000, "fatigue": fatigue, "drowsiness":drowsiness,
            "awake_ms":awake_ms, "sleep_debt_ms":state.debt, "active_sleep":active,
            "slept_ms":sleep_ms, "last_sleep_ms":last_duration, "last_woke_at_ms":last_wake,
            "last_sleep_started_at_ms":history.first().map(|s|s.started_at_ms),
            "woke_today_at_ms":last_wake.filter(|at| *at >= day_start && *at <= now),
            "consider_rest_at_ms": if active.is_none() { Some(state.awake_since + 16 * HOUR_MS) } else { None },
            "history":history
        }))
    }

    pub(super) fn sleep_evidence(
        &self,
        persona: &str,
        now: i64,
        count: usize,
    ) -> Result<Vec<Value>> {
        let zone = self.life_zone(persona)?;
        let mut query = self.conn.prepare(&format!(
            "SELECT {SLEEP_COLUMNS} FROM companion_sleep WHERE persona_id IN ({MEMBERS})
             AND started_at_ms<=?2 ORDER BY started_at_ms DESC,id LIMIT ?3"
        ))?;
        let records = query.query_map(params![persona, now, count as i64], read_sleep)?;
        let local = |time: i64| -> Result<String> {
            let context = zone.at(time)?;
            Ok(format!(
                "{} {} ({})",
                context.local_date, context.local_time, context.zone
            ))
        };
        let mut evidence = Vec::new();
        for record in records {
            let sleep = record?;
            evidence.push(json!({
                "type":sleep.kind,"fell_asleep":local(sleep.started_at_ms)?,
                "wake_plan":local(sleep.expected_end_at_ms)?,
                "woke":sleep.ended_at_ms.map(local).transpose()?,
                "reason":sleep.end_reason,
                "sleep_minutes":sleep.slept_between(sleep.started_at_ms,sleep.ended_at_ms.unwrap_or(now).min(sleep.expected_end_at_ms))/MINUTE_MS
            }));
        }
        Ok(evidence)
    }

    pub(super) fn sleep_timeline(&self, persona: &str, start: i64, end: i64) -> Result<Vec<Value>> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT {SLEEP_COLUMNS} FROM companion_sleep WHERE persona_id IN ({MEMBERS})
             AND started_at_ms<?3 AND coalesce(ended_at_ms,expected_end_at_ms)>=?2 ORDER BY started_at_ms DESC LIMIT 32",
        ))?;
        let mut timeline = Vec::new();
        for row in statement.query_map(params![persona, start, end], read_sleep)? {
            let sleep = row?;
            let label = if sleep.kind == "night" {
                "虚拟睡眠"
            } else {
                "虚拟午睡"
            };
            let mut add = |kind: &str, at: i64, text: String| {
                if (start..end).contains(&at) {
                    timeline.push(json!({
                        "id":format!("{}/{kind}",sleep.id), "source_id":sleep.id,
                        "source_kind": if sleep.end_reason.as_deref()==Some("inferred") && kind=="wake" {"inferred"} else {"virtual"},
                        "kind":kind,"text":text,"at_ms":at,"recorded_at_ms": if kind=="wake" {sleep.recorded_at_ms} else {at}
                    }));
                }
            };
            add("sleep", sleep.started_at_ms, format!("进入{label}"));
            if let Some(at) = sleep.chat_interruption_at_ms {
                add(
                    "interruption",
                    at,
                    "为实际收到的聊天短暂醒来，随后继续休息".into(),
                );
            }
            if let Some(at) = sleep.ended_at_ms {
                let text = match sleep.end_reason.as_deref() {
                    Some("inferred") => format!("{label}结束（重启后按已保存的计划推算）"),
                    Some("disabled") => format!("{label}随虚拟生活关闭而结束"),
                    _ => format!("{label}结束，起床"),
                };
                add("wake", at, text);
            }
        }
        Ok(timeline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{ChatSettings, StartChat};
    use chrono::DateTime;
    use uuid::Uuid;

    fn instant(value: &str) -> i64 {
        DateTime::parse_from_rfc3339(value)
            .unwrap()
            .timestamp_millis()
    }

    fn start(
        path: &std::path::Path,
        at: i64,
        preference: SleepPreference,
    ) -> (Store, String, CompanionPreferences) {
        let mut store = Store::open(path).unwrap();
        store.set_device_platform("android").unwrap();
        let id = store.active_persona_id().unwrap();
        let prefs = CompanionPreferences {
            sleep_preference: preference,
            life_timezone: Some("Asia/Shanghai".into()),
            ..Default::default()
        };
        store.save_companion_preferences(&id, &prefs).unwrap();
        store
            .conn
            .execute(
                "INSERT INTO companion_hosts VALUES(?1,?2,?3,?4,'rest')",
                params![id, store.device_id, store.boot_id, at - HOUR_MS],
            )
            .unwrap();
        store
            .advance_rhythm(&id, &prefs, at - 16 * HOUR_MS, false)
            .unwrap();
        store.advance_rhythm(&id, &prefs, at, false).unwrap();
        assert_eq!(
            store.recommended_sleep(&id, &prefs, at).unwrap(),
            Some(SleepKind::Night)
        );
        assert!(
            store
                .begin_sleep(&id, &prefs, SleepKind::Night, at)
                .unwrap()
        );
        (store, id, prefs)
    }

    #[test]
    fn normal_and_late_sleep_keep_the_saved_wake_across_dates_and_restarts() {
        for (preference, sleeps, mid, wakes) in [
            (
                SleepPreference::Regular,
                "2026-12-01T23:40:00+08:00",
                "2026-12-02T07:00:00+08:00",
                "2026-12-02T08:15:00+08:00",
            ),
            (
                SleepPreference::NightOwl,
                "2026-12-02T04:25:00+08:00",
                "2026-12-02T09:00:00+08:00",
                "2026-12-02T13:10:00+08:00",
            ),
        ] {
            let path = tempfile::tempdir().unwrap();
            let database = path.path().join("test.sqlite");
            let (mut store, persona, prefs) = start(&database, instant(sleeps), preference);
            store
                .conn
                .execute(
                    "UPDATE companion_sleep SET expected_end_at_ms=?1 WHERE persona_id=?2",
                    params![instant(wakes), persona],
                )
                .unwrap();
            let pre = store.rhythm_snapshot(&persona, instant(sleeps)).unwrap();
            assert!(
                store
                    .advance_rhythm(&persona, &prefs, instant(mid), true)
                    .unwrap()
            );
            let during = store.rhythm_snapshot(&persona, instant(mid)).unwrap();
            assert_eq!(during["phase"], "sleeping");
            assert_eq!(during["slept_ms"], instant(mid) - instant(sleeps));
            assert!(during["energy"].as_i64().unwrap() > pre["energy"].as_i64().unwrap());
            drop(store);
            let mut restored = Store::open(&database).unwrap();
            assert!(
                !restored
                    .advance_rhythm(&persona, &prefs, instant(wakes) + MINUTE_MS, true)
                    .unwrap()
            );
            let state = restored
                .rhythm_snapshot(&persona, instant(wakes) + MINUTE_MS)
                .unwrap();
            assert_eq!(state["last_woke_at_ms"], instant(wakes));
            assert_eq!(state["last_sleep_ms"], instant(wakes) - instant(sleeps));
            assert_eq!(state["history"][0]["end_reason"], "inferred");
            assert_eq!(state["awake_ms"], MINUTE_MS);
            let timeline = restored
                .life_diary(&persona, state["time"]["day"].as_i64().unwrap())
                .unwrap();
            assert!(
                timeline["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["source_kind"] == "inferred" && e["kind"] == "wake")
            );
            let counts:(i64,i64)=restored.conn.query_row(
                "SELECT (SELECT count(*) FROM api_usage_records),(SELECT count(*) FROM companion_proactive)",
                [], |r|Ok((r.get(0)?,r.get(1)?)),
            ).unwrap();
            assert_eq!(counts, (0, 0));
        }
    }

    #[test]
    fn real_chat_during_sleep_does_not_force_wake_or_penalize_relationship() {
        let sleeps = instant("2026-12-02T04:25:00+08:00");
        let (mut store, persona, prefs) = start(
            std::path::Path::new(":memory:"),
            sleeps,
            SleepPreference::NightOwl,
        );
        let (request, event) = store
            .begin_chat(
                &StartChat {
                    request_id: Uuid::new_v4().to_string(),
                    conversation_id: persona.clone(),
                    text: Some("早上好，你昨天几点睡的？".into()),
                    regenerate_user_id: None,
                },
                &ChatSettings::default(),
            )
            .map(|r| (r.user_message_id, r.request_id))
            .unwrap();
        let was = store.bond_snapshot(&persona).unwrap().applied_events;
        let chatted = sleeps + HOUR_MS;
        store
            .conn
            .execute(
                "UPDATE messages SET created_at_ms=?1 WHERE id=?2",
                params![chatted, request],
            )
            .unwrap();
        let context = store
            .build_conversation_context_at(&persona, &ChatSettings::default(), None, chatted)
            .unwrap();
        assert!(
            context.messages[0]
                .content
                .contains("\"phase\":\"sleeping\"")
        );
        assert!(!event.is_empty());
        assert!(
            store
                .advance_rhythm(&persona, &prefs, chatted + 1000, false)
                .unwrap()
        );
        assert_eq!(
            store.rhythm_snapshot(&persona, chatted + 1000).unwrap()["phase"],
            "briefly_awake"
        );
        assert!(
            store
                .advance_rhythm(&persona, &prefs, chatted + 3 * MINUTE_MS, false)
                .unwrap()
        );
        assert_eq!(
            store
                .rhythm_snapshot(&persona, chatted + 3 * MINUTE_MS)
                .unwrap()["phase"],
            "sleeping"
        );
        assert_eq!(store.bond_snapshot(&persona).unwrap().applied_events, was);
    }

    #[test]
    fn autonomous_diary_keeps_the_sleep_source_date_when_written_later() {
        let sleeps = instant("2026-12-01T23:40:00+08:00");
        let wakes = instant("2026-12-02T08:15:00+08:00");
        let (mut store, persona, mut prefs) = start(
            std::path::Path::new(":memory:"),
            sleeps,
            SleepPreference::Regular,
        );
        store
            .conn
            .execute(
                "UPDATE companion_sleep SET expected_end_at_ms=?1 WHERE persona_id=?2",
                params![wakes, persona],
            )
            .unwrap();
        assert!(
            !store
                .advance_rhythm(&persona, &prefs, wakes, false)
                .unwrap()
        );
        prefs.diary_enabled = true;
        prefs.proactive_token_budget = 20_000;
        store.save_companion_preferences(&persona, &prefs).unwrap();
        let writes = wakes + 24 * HOUR_MS;
        let job = store.prepare_diary(writes).unwrap().unwrap();
        assert!(
            job.prompt[1]
                .content
                .contains(r#""life_date":"2026-12-02""#)
        );
        assert!(store.finish_diary(&job,writes,
            r#"{"write":true,"title":"睡醒的小记","body":"睡醒后想留下今天的第一条虚拟生活记录。"}"#,
            &super::super::meter::ModelMeter::default(),false).unwrap());
        let notes = store.list_diary(&persona, &Default::default()).unwrap();
        assert_eq!(notes[0].source_at_ms, Some(wakes));
        assert_eq!(notes[0].source_local_date.as_deref(), Some("2026-12-02"));
        assert_eq!(notes[0].created_at_ms, writes);
        assert_eq!(notes[0].source_kind, "virtual");
    }

    #[test]
    fn long_run_advances_in_utc_and_only_infers_scheduled_sleep() {
        let mut store = Store::open(":memory:").unwrap();
        store.set_device_platform("android").unwrap();
        let persona = store.active_persona_id().unwrap();
        let prefs = CompanionPreferences {
            life_timezone: Some("America/New_York".into()),
            ..Default::default()
        };
        store.save_companion_preferences(&persona, &prefs).unwrap();
        let anchor = instant("2026-10-25T12:00:00Z");
        store
            .conn
            .execute(
                "INSERT INTO companion_hosts VALUES(?1,?2,?3,?4,'rest')",
                params![persona, store.device_id, store.boot_id, anchor],
            )
            .unwrap();
        for hour in 0..24 * 42 {
            let now = anchor + hour * HOUR_MS;
            let sleeping = store
                .advance_rhythm(&persona, &prefs, now, hour % 11 == 0)
                .unwrap();
            if !sleeping && let Some(kind) = store.recommended_sleep(&persona, &prefs, now).unwrap()
            {
                assert!(store.begin_sleep(&persona, &prefs, kind, now).unwrap());
            }
            let rhythm = store.rhythm_snapshot(&persona, now).unwrap();
            assert_eq!(rhythm["as_of_ms"], now);
            assert!((0..=100).contains(&rhythm["energy"].as_i64().unwrap()));
            let count:i64=store.conn.query_row(
                "SELECT count(*) FROM companion_sleep WHERE persona_id=?1 AND ended_at_ms IS NULL",
                [&persona],|r|r.get(0),
            ).unwrap();
            assert!(count <= 1);
        }
        let completed: i64 = store
            .conn
            .query_row(
                "SELECT count(*) FROM companion_sleep WHERE ended_at_ms IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(completed >= 30);
        assert_eq!(store.usage_summary().unwrap().requests, 0);
        assert_eq!(store.diagnostics().unwrap().integrity, "ok");
    }
}
