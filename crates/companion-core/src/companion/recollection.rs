//! Select real, authorized memories before taking a lease or spending model tokens.
use super::{MEMBERS, diary, excerpt, intelligence::DAY_MS, life, stable_id};
use crate::{Result, storage::Store};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

const MAX_PENDING_AGE: i64 = 15 * 60_000;

impl Store {
    pub fn stage_memory_recollection(&mut self, now: i64) -> Result<()> {
        for persona in self.personas()? {
            let p = &persona.id;
            if !self.owns_life(p)? {
                continue;
            }
            let pref = self.companion_preferences(p)?;
            let host: bool = self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM companion_hosts WHERE persona_id=?1 AND device_id=?2)",
                params![p, self.device_id],
                |r| r.get(0),
            )?;
            if !host {
                continue;
            }
            let pending = {
                let mut q = self.conn.prepare("SELECT id,created_at_ms FROM companion_proactive WHERE persona_id=?1 AND host_device_id=?2 AND (source_memory_id IS NOT NULL OR source_diary_id IS NOT NULL) AND state='candidate'")?;
                q.query_map(params![p, self.device_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?
            };
            let mut retain = false;
            for (id, created) in pending {
                if pref.proactive_enabled
                    && pref.proactive_model_enabled
                    && pref.memory_context
                    && pref.proactive_mode != "off"
                    && (0..=MAX_PENDING_AGE).contains(&now.saturating_sub(created))
                    && eligible(&self.conn, &id, now)?
                {
                    retain = true;
                } else {
                    self.conn.execute("UPDATE companion_proactive SET state='dismissed' WHERE id=?1 AND state='candidate'", [&id])?;
                }
            }
            if retain
                || !pref.proactive_model_enabled
                || !pref.memory_context
                || !life::policy(&self.conn, p, &pref, now, &self.bond_snapshot(p)?.stage)?
            {
                continue;
            }
            if let Some(entry) = pick_diary(&self.conn, p, now)? {
                let id = stable_id("diary-share", &format!("{p}/{}", entry.id));
                self.conn.execute("INSERT OR IGNORE INTO companion_proactive(id,persona_id,source_diary_id,host_device_id,content,created_at_ms,state)
                    VALUES(?1,?2,?3,?4,'',?5,'candidate')",params![id,p,entry.id,self.device_id,now])?;
                continue;
            }
            let archive_allowed =
                pref.archive_recollection && self.persona_settings(p)?.include_history;
            let picked: Option<(String, String)> = self.conn.query_row(&format!(
                "SELECT m.id,m.version_event_id FROM companion_memory_context x JOIN memories m ON m.id=x.memory_id
                 JOIN companion_memory_meta d ON d.memory_id=m.id
                 WHERE x.persona_id IN ({MEMBERS}) AND x.state='active' AND x.recall_allowed=1 AND x.confidence_milli>=700
                 AND m.sensitivity='api_allowed' AND m.is_deleted=0 AND m.importance_milli>=500
                 AND (d.topic_key NOT LIKE 'archive/%' OR ?6=1)
                 AND x.occurred_at_ms BETWEEN 1 AND ?2-1800000
                 AND (x.is_event=0 OR (x.due_at_ms IS NULL AND x.occurred_at_ms>=?2-?3)
                      OR x.due_at_ms BETWEEN ?2-?4 AND ?2)
                 AND (d.source_message_id IS NULL OR EXISTS(SELECT 1 FROM messages src WHERE src.id=d.source_message_id AND src.is_deleted=0 AND src.role='user'))
                 AND NOT EXISTS (SELECT 1 FROM companion_proactive prev
                   LEFT JOIN companion_memory_meta prior ON prior.memory_id=prev.source_memory_id
                   WHERE prev.persona_id IN ({MEMBERS}) AND prev.source_memory_id IS NOT NULL
                   AND (prev.source_memory_id=m.id OR prev.created_at_ms>?2-?5
                   OR (d.topic_key<>'' AND prior.topic_key=d.topic_key AND prev.created_at_ms>?2-?3)))
                 ORDER BY CASE WHEN x.due_at_ms IS NOT NULL THEN 2 WHEN x.is_event=1 THEN 1 ELSE 0 END DESC,
                   coalesce(d.pinned,0) DESC,m.importance_milli DESC,x.confidence_milli DESC,x.occurred_at_ms DESC,m.id
                 LIMIT 1"), params![p,now,30*DAY_MS,7*DAY_MS,pref.proactive_interval_minutes*60_000,archive_allowed], |r| Ok((r.get(0)?,r.get(1)?))).optional()?;
            if let Some((memory, revision)) = picked {
                let share = stable_id("memory-recollection", &format!("{p}/{memory}"));
                self.conn.execute("INSERT OR IGNORE INTO companion_proactive(id,persona_id,source_memory_id,source_memory_revision,host_device_id,content,created_at_ms,state) VALUES(?1,?2,?3,?4,?5,'',?6,'candidate')", params![share,p,memory,revision,self.device_id,now])?;
            }
        }
        Ok(())
    }

    pub(crate) fn recollection_evidence(
        &self,
        id: &str,
        persona: &str,
        now: i64,
    ) -> Result<Option<Value>> {
        if !eligible(&self.conn, id, now)? {
            return Ok(None);
        }
        if let Some(entry) = diary_for_share(&self.conn, id)? {
            let video_url = if entry.source_kind == "tool" {
                diary::video_evidence_url(&self.conn, persona, &entry.source_id)?
            } else {
                None
            };
            return Ok(Some(
                json!({"diary":{"id":entry.id,"title":entry.title,"reflection":excerpt(&entry.body,550),"source_kind":entry.source_kind,
                "source_id":entry.source_id,"written_at_ms":entry.created_at_ms,"verified_video_url":video_url},
                "device_time":self.time_evidence(persona,now)?,"role_interests":self.persona_interest_evidence(persona)?}),
            ));
        }
        let source = self.conn.query_row("SELECT m.id,m.text,d.source_message_id,d.source_kind,x.is_event,x.shared_story,x.occurred_at_ms,x.due_at_ms,x.reminder_allowed FROM companion_proactive p JOIN memories m ON m.id=p.source_memory_id JOIN companion_memory_context x ON x.memory_id=m.id JOIN companion_memory_meta d ON d.memory_id=m.id WHERE p.id=?1 AND p.persona_id=?2", params![id,persona], |r| Ok(json!({
            "id":r.get::<_,String>(0)?,"statement":excerpt(&r.get::<_,String>(1)?,160),
            "source_message_id":r.get::<_,Option<String>>(2)?,"source_kind":r.get::<_,String>(3)?,
            "is_event":r.get::<_,bool>(4)?,"shared_story":r.get::<_,bool>(5)?,
            "occurred_at_ms":r.get::<_,i64>(6)?,"due_at_ms":r.get::<_,Option<i64>>(7)?,"reminder_allowed":r.get::<_,bool>(8)?,
        })))?;
        let mut time = self.time_evidence(persona, now)?;
        if let Some(obj) = time.as_object_mut() {
            obj.remove("yesterday");
            obj.remove("tomorrow");
        }
        Ok(Some(
            json!({"memory":source,"device_time":time,"role_interests":self.persona_interest_evidence(persona)?}),
        ))
    }
}

fn pick_diary(db: &Connection, persona: &str, now: i64) -> Result<Option<diary::DiaryEntry>> {
    let columns = diary::DIARY_COLUMNS;
    let mut query = db.prepare(&format!("SELECT {columns} FROM companion_diary d
        WHERE d.persona_id IN ({MEMBERS}) AND d.deleted=0 AND d.allow_proactive=1
          AND d.shared_at_ms IS NULL AND d.created_at_ms BETWEEN ?2-?3 AND ?2-3600000
          AND NOT EXISTS(SELECT 1 FROM companion_proactive p WHERE p.persona_id IN ({MEMBERS}) AND p.source_diary_id=d.id)
        ORDER BY (d.source_kind='tool') DESC,d.created_at_ms DESC,d.id LIMIT 12"))?;
    let entries = query.query_map(params![persona, now, 90 * DAY_MS], diary::row)?;
    for entry in entries {
        let entry = entry?;
        if diary::diary_source_visible(db, persona, &entry)? {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

fn diary_for_share(db: &Connection, id: &str) -> Result<Option<diary::DiaryEntry>> {
    let columns = diary::DIARY_COLUMNS;
    Ok(db.query_row(&format!("SELECT {columns} FROM companion_proactive p JOIN companion_diary d ON p.source_diary_id=d.id
          WHERE p.id=?1 AND p.state='candidate' AND d.deleted=0 AND d.allow_proactive=1 AND d.shared_at_ms IS NULL
          AND coalesce((SELECT canonical_id FROM persona_links l WHERE l.alias_id=d.persona_id),d.persona_id)
           =coalesce((SELECT canonical_id FROM persona_links l WHERE l.alias_id=p.persona_id),p.persona_id)"),[id],diary::row).optional()?)
}

pub(crate) fn eligible(db: &Connection, id: &str, now: i64) -> Result<bool> {
    let share: Option<(String,i64)> = db.query_row("SELECT persona_id,created_at_ms FROM companion_proactive WHERE id=?1 AND state='candidate'",
        [id],|r| Ok((r.get(0)?,r.get(1)?))).optional()?;
    let Some((persona, at)) = share else {
        return Ok(false);
    };
    if !(0..=MAX_PENDING_AGE).contains(&now.saturating_sub(at)) {
        return Ok(false);
    }
    if let Some(entry) = diary_for_share(db, id)? {
        return diary::diary_source_visible(db, &persona, &entry);
    }
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM companion_proactive p JOIN memories m ON m.id=p.source_memory_id
        JOIN companion_memory_context x ON x.memory_id=m.id JOIN companion_memory_meta d ON d.memory_id=m.id
        LEFT JOIN companion_preferences cfg ON cfg.persona_id=p.persona_id
        LEFT JOIN persona_chat_preferences cp ON cp.persona_id=p.persona_id
        WHERE p.id=?1 AND m.is_deleted=0 AND m.sensitivity='api_allowed' AND m.version_event_id=p.source_memory_revision
        AND x.state='active' AND x.recall_allowed=1 AND x.occurred_at_ms<=?2
        AND (x.due_at_ms IS NULL OR x.due_at_ms BETWEEN ?2-?3 AND ?2)
        AND (d.topic_key NOT LIKE 'archive/%' OR (coalesce(json_extract(cfg.config_json,'$.archive_recollection'),0)=1
              AND coalesce(json_extract(cp.settings_json,'$.include_history'),1)=1))
        AND (d.source_message_id IS NULL OR EXISTS(SELECT 1 FROM messages src WHERE src.id=d.source_message_id AND src.is_deleted=0)))",
        params![id,now,7*DAY_MS], |r|r.get(0))?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    send: bool,
    #[serde(default)]
    intent: String,
    #[serde(default)]
    message: String,
}

pub(crate) fn read_draft(content: &str) -> Option<(String, String)> {
    let value = content.trim();
    let json = value
        .strip_prefix("```json")
        .and_then(|v| v.strip_suffix("```"))
        .unwrap_or(value);
    let draft: Draft = serde_json::from_str(json).ok()?;
    let message = draft.message.trim();
    if !draft.send
        || !matches!(
            draft.intent.as_str(),
            "recall"
                | "follow_up"
                | "continue_topic"
                | "reminder"
                | "share_interest"
                | "share_diary"
        )
        || message.is_empty()
        || message.chars().count() > 180
        || message.contains("```")
        || message.split(super::intelligence::BUBBLE_SEPARATOR).count() > 3
    {
        return None;
    }
    Some((draft.intent, message.into()))
}
