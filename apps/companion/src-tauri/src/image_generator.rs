use crate::AppState;
use companion_chat::{ChatFailure, comfy};
use companion_core::{storage::Store, video_device::VideoDeviceSlot};
use tauri::{State, WebviewWindow};

pub fn settings(store: &Store) -> Result<comfy::Settings, ChatFailure> {
    store
        .read_video_device(VideoDeviceSlot::ImageGeneration)?
        .map(serde_json::from_value)
        .transpose()
        .map(|saved| saved.unwrap_or_default())
        .map_err(|_| ChatFailure::new("IMAGE_GENERATOR_SETTINGS"))
}

#[tauri::command]
pub fn image_generator_config(
    window: WebviewWindow,
    state: State<'_, AppState>,
    update: Option<comfy::Settings>,
) -> Result<comfy::Settings, ChatFailure> {
    if window.label() != "main" {
        return Err(ChatFailure::new("IMAGE_GENERATOR_SETTINGS"));
    }
    let store = state
        .0
        .store
        .lock()
        .map_err(|_| ChatFailure::new("STORAGE_ERROR"))?;
    if let Some(update) = update {
        update.validate().map_err(ChatFailure::new)?;
        let value = serde_json::to_value(&update)
            .map_err(|_| ChatFailure::new("IMAGE_GENERATOR_SETTINGS"))?;
        store.write_video_device(VideoDeviceSlot::ImageGeneration, Some(value))?;
        return Ok(update);
    }
    settings(&store)
}

#[tauri::command]
pub async fn image_generator_checkpoints(
    window: WebviewWindow,
    endpoint: String,
) -> Result<Vec<String>, ChatFailure> {
    if window.label() != "main" {
        return Err(ChatFailure::new("IMAGE_GENERATOR_SETTINGS"));
    }
    comfy::checkpoints(&comfy::Settings {
        endpoint,
        ..Default::default()
    })
    .await
    .map_err(ChatFailure::new)
}
