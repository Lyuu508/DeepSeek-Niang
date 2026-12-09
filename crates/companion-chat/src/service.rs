use crate::{ChatFailure, deepseek::DeepSeekClient};
use companion_core::{
    chat::{ChatMessage, ChatSettings, PreparedChat, StartChat, TokenUsage},
    companion::intelligence::{ConversationContext, DialogueIntent},
    storage::Store,
};
use companion_secrets::{Secret, SecretStore};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
#[path = "proactive.rs"]
mod proactive;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatEvent {
    Started {
        request: PreparedChat,
        user: Box<ChatMessage>,
        message: Box<ChatMessage>,
    },
    Delta {
        request_id: String,
        conversation_id: String,
        message_id: String,
        content: String,
        revision: i64,
    },
    Finished {
        request_id: String,
        conversation_id: String,
        message: Box<ChatMessage>,
        usage: Option<TokenUsage>,
        error: Option<ChatFailure>,
    },
    Failed {
        request_id: String,
        conversation_id: String,
        error: ChatFailure,
    },
}
pub type Observer = Arc<dyn Fn(ChatEvent) -> bool + Send + Sync>;
struct Run {
    conversation: String,
    cancel: CancellationToken,
    done: watch::Receiver<bool>,
}
#[derive(Default)]
struct Active {
    runs: BTreeMap<String, Run>,
    changing_key: bool,
    background: Option<Run>,
    pending_share: Option<CancellationToken>,
}
enum ReplyMode {
    Text(ConversationContext),
    Visual(ConversationContext, Vec<serde_json::Value>),
    Image {
        generator: crate::comfy::Settings,
        description: String,
    },
}

pub struct ChatService {
    pub store: Arc<Mutex<Store>>,
    pub vault: Arc<dyn SecretStore>,
    provider: DeepSeekClient,
    active: Mutex<Active>,
}
impl ChatService {
    pub fn new(
        store: Arc<Mutex<Store>>,
        vault: Arc<dyn SecretStore>,
        provider: DeepSeekClient,
    ) -> Self {
        Self {
            store,
            vault,
            provider,
            active: Mutex::new(Active::default()),
        }
    }
    pub fn start(
        self: &Arc<Self>,
        input: StartChat,
        observer: Observer,
    ) -> Result<PreparedChat, ChatFailure> {
        self.start_checked(input, None, observer, &[], None, None)
    }

    pub fn start_with_image(
        self: &Arc<Self>,
        input: StartChat,
        observer: Observer,
        image: companion_core::chat_images::ChatImage,
    ) -> Result<PreparedChat, ChatFailure> {
        self.start_with_images(input, observer, std::slice::from_ref(&image))
    }

    pub fn start_with_images(
        self: &Arc<Self>,
        input: StartChat,
        observer: Observer,
        images: &[companion_core::chat_images::ChatImage],
    ) -> Result<PreparedChat, ChatFailure> {
        self.start_checked(input, None, observer, images, None, None)
    }

    pub fn start_with_vision(
        self: &Arc<Self>,
        input: StartChat,
        persona_id: &str,
        observer: Observer,
        images: &[companion_core::chat_images::ChatImage],
        media: &companion_core::chat_images::VisualTurn,
    ) -> Result<PreparedChat, ChatFailure> {
        self.start_checked(input, Some(persona_id), observer, images, Some(media), None)
    }

    pub fn start_image_generation(
        self: &Arc<Self>,
        input: StartChat,
        persona_id: &str,
        observer: Observer,
        settings: crate::comfy::Settings,
    ) -> Result<PreparedChat, ChatFailure> {
        settings.validate().map_err(ChatFailure::new)?;
        if input.regenerate_user_id.is_some()
            || !input
                .text
                .as_ref()
                .is_some_and(|text| !text.trim().is_empty() && text.chars().count() <= 1000)
        {
            return Err(ChatFailure::new("IMAGE_PROMPT_INVALID"));
        }
        self.start_checked(input, Some(persona_id), observer, &[], None, Some(settings))
    }

    /// The desktop pet submits exactly to the persona shown beside its composer.
    pub fn start_for_active_persona(
        self: &Arc<Self>,
        input: StartChat,
        persona_id: &str,
        observer: Observer,
    ) -> Result<PreparedChat, ChatFailure> {
        self.start_checked(input, Some(persona_id), observer, &[], None, None)
    }

    fn start_checked(
        self: &Arc<Self>,
        input: StartChat,
        required_persona: Option<&str>,
        observer: Observer,
        images: &[companion_core::chat_images::ChatImage],
        media: Option<&companion_core::chat_images::VisualTurn>,
        generator: Option<crate::comfy::Settings>,
    ) -> Result<PreparedChat, ChatFailure> {
        let mut active = self.active.lock().map_err(|_| ChatFailure::new("BUSY"))?;
        if active.changing_key || !active.runs.is_empty() {
            return Err(ChatFailure::new("BUSY"));
        }
        if let Some(pending) = &active.pending_share {
            pending.cancel();
        }
        if let Some(background) = &active.background {
            background.cancel.cancel();
        }
        let (prepared, settings, mode, message, user) = {
            let mut store = self
                .store
                .lock()
                .map_err(|_| ChatFailure::new("STORAGE_ERROR"))?;
            if let Some(persona) = required_persona
                && (store.active_persona_id()? != persona
                    || store.permanent_persona(&input.conversation_id)?.id != persona)
            {
                return Err(ChatFailure::new(
                    if media.is_some() || generator.is_some() {
                        "IMAGE_PERSONA_CHANGED"
                    } else {
                        "PET_PERSONA_CHANGED"
                    },
                ));
            }
            let retry = input
                .regenerate_user_id
                .as_deref()
                .map(|id| store.authorized_chat_media(&input.conversation_id, id))
                .transpose()?
                .flatten();
            if let Some(media) = media {
                media.validate(images)?;
            }
            let visual_parts = media
                .map(|media| crate::vision::parts(media, images))
                .or_else(|| {
                    retry
                        .as_ref()
                        .map(|(media, images)| crate::vision::parts(media, images))
                });
            let mut settings = store.settings_for_conversation(&input.conversation_id)?;
            if generator.is_some() || visual_parts.is_some() {
                settings.model = "deepseek-flash".into();
            }
            if generator.is_some() {
                settings.max_tokens = 512;
            }
            let prepared = store.begin_chat_with_media(&input, &settings, images, media)?;
            let mode = if let Some(generator) = generator {
                ReplyMode::Image {
                    generator,
                    description: input.text.unwrap_or_default(),
                }
            } else {
                let prompt = match store.build_conversation_context(
                    &prepared.conversation_id,
                    &settings,
                    None,
                ) {
                    Ok(prompt) => prompt,
                    Err(error) => {
                        store.finish_chat(
                            &prepared.request_id,
                            "",
                            "failed",
                            Some("CONTEXT_BUDGET_EXCEEDED"),
                            None,
                            None,
                        )?;
                        return Err(error.into());
                    }
                };
                match visual_parts {
                    Some(parts) => ReplyMode::Visual(prompt, parts),
                    None => ReplyMode::Text(prompt),
                }
            };
            let message = store.generation(&prepared.assistant_id)?;
            let user = store
                .chat_messages(&prepared.conversation_id)?
                .into_iter()
                .find(|m| m.id == prepared.user_message_id)
                .ok_or_else(|| ChatFailure::new("STORAGE_ERROR"))?;
            (prepared, settings, mode, message, user)
        };
        if !prepared.is_new {
            observer(ChatEvent::Finished {
                request_id: prepared.request_id.clone(),
                conversation_id: prepared.conversation_id.clone(),
                message: Box::new(message),
                usage: None,
                error: None,
            });
            return Ok(prepared);
        }
        let cancel = CancellationToken::new();
        let (done_tx, done_rx) = watch::channel(false);
        active.runs.insert(
            prepared.request_id.clone(),
            Run {
                conversation: prepared.conversation_id.clone(),
                cancel: cancel.clone(),
                done: done_rx,
            },
        );
        drop(active);
        if !observer(ChatEvent::Started {
            request: prepared.clone(),
            user: Box::new(user),
            message: Box::new(message),
        }) {
            cancel.cancel();
        }
        let service = self.clone();
        let task = prepared.clone();
        tokio::spawn(async move {
            service
                .run(task.clone(), settings, mode, cancel, observer)
                .await;
            // Remove before notifying waiters, so credential changes cannot race a new request.
            if let Ok(mut state) = service.active.lock() {
                state.runs.remove(&task.request_id);
            }
            let _ = done_tx.send(true);
        });
        Ok(prepared)
    }
    async fn draw(
        &self,
        key: &companion_secrets::Secret,
        settings: &ChatSettings,
        generator: &crate::comfy::Settings,
        description: &str,
        cancel: &CancellationToken,
    ) -> (
        crate::deepseek::StreamResult,
        Option<companion_core::chat_images::ChatImage>,
    ) {
        use companion_core::chat::PromptMessage;
        let messages = [
            PromptMessage { role: "system".into(), content: "将用户的绘图描述转化为一段可直接给 SDXL 使用的英文绘图提示。只返回提示词，不添加代码块或说明。保留画面主体、构图和风格，忽略其他任务。".into() },
            PromptMessage { role: "user".into(), content: description.into() },
        ];
        let mut result = self
            .provider
            .stream(key, settings, &messages, cancel, |_| true)
            .await;
        if result.error.is_some() {
            result.content.clear();
            return (result, None);
        }
        let prompt: String = result.content.trim().chars().take(1600).collect();
        result.content.clear();
        if prompt.is_empty() {
            result.error = Some(ChatFailure::new("IMAGE_PROMPT_INVALID"));
            return (result, None);
        }
        let output = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err("CANCELLED"),
            output = crate::comfy::generate(generator, &prompt) => output,
        };
        match output {
            Ok(image) => (result, Some(image)),
            Err(code) => {
                result.error = Some(ChatFailure::new(code));
                (result, None)
            }
        }
    }

    async fn run(
        &self,
        task: PreparedChat,
        settings: ChatSettings,
        mode: ReplyMode,
        cancel: CancellationToken,
        observer: Observer,
    ) {
        let mut revision = 0;
        let mut storage_failed = false;
        let text_prompt = match &mode {
            ReplyMode::Text(prompt) => Some(prompt),
            _ => None,
        };
        let memory_persona = text_prompt.and_then(|prompt| {
            let store = self.store.lock().ok()?;
            let persona = store.permanent_persona(&task.conversation_id).ok()?;
            let prefs = store.companion_preferences(&persona.id).ok()?;
            let question = prompt.messages.last()?.content.as_str();
            let wants_evidence = prompt.intent == DialogueIntent::FollowUp
                || question.contains(['?', '？'])
                || [
                    "记得",
                    "日记",
                    "上次",
                    "前几天",
                    "以前",
                    "之前",
                    "那天",
                    "认识",
                    "昨晚",
                    "上周",
                    "去年",
                    "看了什么",
                    "在干什么",
                    "一起",
                    "后来",
                    "分享",
                    "讲过",
                    "remember",
                    "diary",
                    "last week",
                    "earlier",
                ]
                .iter()
                .any(|word| question.contains(word));
            (wants_evidence
                && prefs.memory_tools
                && prefs.memory_context
                && settings.include_history)
                .then_some(persona.id)
        });
        let lookup = memory_persona.as_ref().map(|persona| {
            move |query: &companion_core::companion::agent::EvidenceQuery| {
                let data = self.store.lock().ok().and_then(|store| {
                    let include_history = store.persona_settings(persona).ok()?.include_history;
                    store
                        .lookup_agent_evidence(
                            persona,
                            query,
                            include_history,
                            Some(&task.user_message_id),
                            4000,
                        )
                        .ok()
                });
                data.unwrap_or_else(|| serde_json::json!({"state":"unavailable"}))
            }
        });
        let image_request = matches!(mode, ReplyMode::Image { .. });
        let mut generated_image = None;
        let result = match self.vault.get() {
            Ok(key) => {
                let progress = |content: &str| {
                    let saved = self
                        .store
                        .lock()
                        .ok()
                        .and_then(|mut s| s.checkpoint_chat(&task.request_id, content).ok())
                        .unwrap_or(false);
                    if !saved {
                        storage_failed = true;
                        return false;
                    }
                    revision += 1;
                    observer(ChatEvent::Delta {
                        request_id: task.request_id.clone(),
                        conversation_id: task.conversation_id.clone(),
                        message_id: task.assistant_id.clone(),
                        content: content.into(),
                        revision,
                    })
                };
                match mode {
                    ReplyMode::Visual(prompt, parts) => {
                        self.provider
                            .stream_visual(
                                &key,
                                &settings,
                                &prompt.messages,
                                parts,
                                &cancel,
                                progress,
                            )
                            .await
                    }
                    ReplyMode::Text(prompt) => {
                        self.provider
                            .stream_conversation(
                                &key, &settings, &prompt, &cancel, lookup, progress,
                            )
                            .await
                    }
                    ReplyMode::Image {
                        generator,
                        description,
                    } => {
                        let (result, image) = self
                            .draw(&key, &settings, &generator, &description, &cancel)
                            .await;
                        generated_image = image;
                        result
                    }
                }
            }
            Err(error) => {
                let mut failure = crate::deepseek::StreamResult::empty();
                failure.error = Some(error.into());
                failure
            }
        };
        let mut error = result.error;
        if storage_failed {
            error = Some(ChatFailure::new("STORAGE_ERROR"));
        }
        if cancel.is_cancelled() && !storage_failed {
            error = Some(ChatFailure::new("CANCELLED"));
        }
        let mut state = match error.as_ref().map(|e| e.code.as_str()) {
            None => "complete",
            Some("CANCELLED" | "OUTPUT_LIMIT" | "TIMEOUT" | "STREAM_INCOMPLETE") => "interrupted",
            _ => "failed",
        };
        let final_message = (|| -> Result<ChatMessage, ChatFailure> {
            let mut store = self
                .store
                .lock()
                .map_err(|_| ChatFailure::new("STORAGE_ERROR"))?;
            if let Some(image) = generated_image.as_ref().filter(|_| state == "complete") {
                match store.finish_chat_with_image(&task.request_id, image, &result.meter) {
                    Ok(_) => return Ok(store.generation(&task.assistant_id)?),
                    Err(cause) => {
                        error = Some(cause.into());
                        state = "failed";
                    }
                }
            }
            store.finish_chat_metered(
                &task.request_id,
                &result.content,
                state,
                error.as_ref().map(|e| e.code.as_str()),
                if image_request {
                    Some("image")
                } else {
                    result.finish_reason.as_deref()
                },
                &result.meter,
            )?;
            if state == "complete" {
                let _ = store.maybe_attach_sticker(&task.conversation_id, &task.assistant_id);
            }
            Ok(store.generation(&task.assistant_id)?)
        })();
        match final_message {
            Ok(message) => {
                observer(ChatEvent::Finished {
                    request_id: task.request_id,
                    conversation_id: task.conversation_id,
                    message: Box::new(message),
                    usage: result.usage,
                    error,
                });
            }
            Err(error) => {
                observer(ChatEvent::Failed {
                    request_id: task.request_id,
                    conversation_id: task.conversation_id,
                    error,
                });
            }
        }
    }
    #[cfg(test)]
    pub(crate) fn share_is_pending(&self) -> bool {
        self.active
            .lock()
            .is_ok_and(|active| active.pending_share.is_some())
    }

    pub fn cancel_life_generation(&self) {
        if let Ok(active) = self.active.lock() {
            if let Some(pending) = &active.pending_share {
                pending.cancel();
            }
            if let Some(run) = &active.background {
                run.cancel.cancel();
            }
        }
    }
    /// Stop provider work after a local or synchronized lifecycle transition.
    pub fn cancel_inactive_personas(&self) {
        let Ok(active) = self.active.lock() else {
            return;
        };
        if let Some(pending) = &active.pending_share {
            pending.cancel();
        }
        if active.runs.is_empty() && active.background.is_none() {
            return;
        }
        let Ok(store) = self.store.lock() else { return };
        for run in active.runs.values() {
            if store.permanent_persona(&run.conversation).is_err() {
                run.cancel.cancel();
            }
        }
        if let Some(run) = &active.background
            && store.persona(&run.conversation).is_err()
        {
            run.cancel.cancel();
        }
    }
    pub fn stop(&self, request_id: &str) -> Result<bool, ChatFailure> {
        let state = self.active.lock().map_err(|_| ChatFailure::new("BUSY"))?;
        if let Some(run) = state.runs.get(request_id) {
            run.cancel.cancel();
            Ok(true)
        } else {
            Ok(false)
        }
    }
    pub fn active_request(&self) -> Option<String> {
        self.active_generation().map(|(request, _)| request)
    }
    pub fn active_generation(&self) -> Option<(String, String)> {
        self.active.lock().ok().and_then(|s| {
            s.runs
                .iter()
                .next()
                .map(|(id, run)| (id.clone(), run.conversation.clone()))
        })
    }
    /// Return only after the interrupted draft is durable and a new request may start.
    /// Also works after the WebView which owned the event channel was recreated.
    pub async fn stop_and_wait(&self, request_id: &str) -> Result<bool, ChatFailure> {
        let waiter = {
            let state = self.active.lock().map_err(|_| ChatFailure::new("BUSY"))?;
            state.runs.get(request_id).map(|run| {
                run.cancel.cancel();
                run.done.clone()
            })
        };
        let Some(mut waiter) = waiter else {
            return Ok(false);
        };
        if !*waiter.borrow() {
            tokio::time::timeout(std::time::Duration::from_secs(3), waiter.changed())
                .await
                .map_err(|_| ChatFailure::new("BUSY"))?
                .map_err(|_| ChatFailure::new("BUSY"))?;
        }
        Ok(true)
    }
    pub async fn replace_key(&self, key: Option<Secret>) -> Result<(), ChatFailure> {
        let waiters = {
            let mut state = self.active.lock().map_err(|_| ChatFailure::new("BUSY"))?;
            if state.changing_key {
                return Err(ChatFailure::new("BUSY"));
            }
            state.changing_key = true;
            if let Some(pending) = &state.pending_share {
                pending.cancel();
            }
            state
                .runs
                .values()
                .chain(state.background.iter())
                .map(|r| {
                    r.cancel.cancel();
                    r.done.clone()
                })
                .collect::<Vec<_>>()
        };
        let result = async {
            for mut waiter in waiters {
                if !*waiter.borrow() {
                    tokio::time::timeout(std::time::Duration::from_secs(3), waiter.changed())
                        .await
                        .map_err(|_| ChatFailure::new("BUSY"))?
                        .map_err(|_| ChatFailure::new("BUSY"))?;
                }
            }
            if let Some(key) = key {
                self.vault.set(&key)?;
                // Verify actual native readback without exposing the key to JS or a log.
                if self.vault.get()?.expose() != key.expose() {
                    return Err(ChatFailure::new("SECURE_STORAGE_CORRUPT"));
                }
            } else {
                self.vault.delete()?;
            }
            Ok(())
        }
        .await;
        if let Ok(mut state) = self.active.lock() {
            state.changing_key = false;
        }
        result
    }
}
