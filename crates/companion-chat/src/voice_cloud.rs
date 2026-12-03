//! Volcengine Doubao v3 HTTP speech synthesis. Credentials never enter the request body.
use base64::{Engine, engine::general_purpose::STANDARD};
use companion_secrets::Secret;
use reqwest::{Client, redirect::Policy};
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const DOUBAO_ENDPOINT: &str = "https://openspeech.bytedance.com/api/v3/tts/unidirectional";
const SAMPLE_RATE: u32 = 24_000;
const WAV_LIMIT: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SpeechProvider {
    OpenAi,
    Compatible,
    Doubao,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SpeechSettings {
    pub provider: SpeechProvider,
    pub endpoint: String,
    pub model: String,
    pub voice_id: String,
    pub speaker_id: String,
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            provider: SpeechProvider::Doubao,
            endpoint: DOUBAO_ENDPOINT.into(),
            model: "seed-tts-2.0".into(),
            voice_id: "zh_female_vv_uranus_bigtts".into(),
            speaker_id: String::new(),
        }
    }
}

fn valid_id(value: &str, allow_empty: bool) -> bool {
    (allow_empty || !value.is_empty())
        && value.len() <= 160
        && value
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b"-_".contains(&ch))
}

impl SpeechSettings {
    pub fn is_doubao(&self) -> bool {
        self.provider == SpeechProvider::Doubao
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.is_doubao()
            || self.endpoint != DOUBAO_ENDPOINT
            || !matches!(self.model.as_str(), "seed-tts-2.0" | "seed-icl-2.0")
            || !valid_id(&self.voice_id, false)
            || !self.speaker_id.is_empty()
        {
            return Err("VOICE_CLOUD_SETTINGS");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpeechBinding {
    pub enabled: bool,
    pub voice_id: String,
    pub auto: bool,
    pub doubao: bool,
}

impl SpeechBinding {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !valid_id(&self.voice_id, true) {
            return Err("VOICE_CLOUD_SETTINGS");
        }
        Ok(())
    }
}

fn request(
    settings: &SpeechSettings,
    binding: &SpeechBinding,
    text: &str,
    speed: f32,
) -> serde_json::Value {
    let voice = if binding.voice_id.is_empty() {
        &settings.voice_id
    } else {
        &binding.voice_id
    };
    let rate = ((speed.clamp(0.7, 1.3) - 1.0) * 100.0).round() as i32;
    serde_json::json!({
        "req_params": {
            "text": text, "speaker": voice,
            "audio_params": { "format": "pcm", "sample_rate": SAMPLE_RATE, "speech_rate": rate },
        }
    })
}

#[derive(Deserialize)]
struct AudioChunk {
    code: i32,
    data: Option<String>,
}

fn audio_from_response(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut pcm = Vec::new();
    for chunk in serde_json::Deserializer::from_slice(bytes).into_iter::<AudioChunk>() {
        let chunk = chunk.map_err(|_| "VOICE_INVALID_AUDIO")?;
        if chunk.code != 0 && chunk.code != 20_000_000 {
            return Err("VOICE_SYNTHESIS_FAILED");
        }
        if let Some(data) = chunk.data {
            let samples = STANDARD.decode(data).map_err(|_| "VOICE_INVALID_AUDIO")?;
            if pcm.len() + samples.len() + 44 > WAV_LIMIT {
                return Err("VOICE_INVALID_AUDIO");
            }
            pcm.extend(samples);
        }
    }
    if pcm.is_empty() || !pcm.len().is_multiple_of(2) {
        return Err("VOICE_INVALID_AUDIO");
    }
    let length = pcm.len() as u32;
    let mut wav = Vec::with_capacity(pcm.len() + 44);
    wav.extend(b"RIFF");
    wav.extend((36 + length).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend(1_u16.to_le_bytes());
    wav.extend(1_u16.to_le_bytes());
    wav.extend(SAMPLE_RATE.to_le_bytes());
    wav.extend((SAMPLE_RATE * 2).to_le_bytes());
    wav.extend(2_u16.to_le_bytes());
    wav.extend(16_u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(length.to_le_bytes());
    wav.extend(pcm);
    Ok(wav)
}

pub async fn speak(
    settings: &SpeechSettings,
    binding: &SpeechBinding,
    key: &Secret,
    text: &str,
    speed: f32,
) -> Result<Vec<u8>, &'static str> {
    settings.validate()?;
    binding.validate()?;
    if text.trim().is_empty() || text.chars().count() > 280 {
        return Err("VOICE_TEXT_LENGTH");
    }
    let client = Client::builder()
        .redirect(Policy::none())
        .https_only(true)
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(35))
        .build()
        .map_err(|_| "VOICE_CLOUD_NETWORK")?;
    let mut response = client
        .post(DOUBAO_ENDPOINT)
        .header("X-Api-Key", key.expose())
        .header("X-Api-Resource-Id", &settings.model)
        .header("X-Api-Request-Id", uuid::Uuid::new_v4().to_string())
        .json(&request(settings, binding, text, speed))
        .send()
        .await
        .map_err(|_| "VOICE_CLOUD_NETWORK")?;
    match response.status().as_u16() {
        401 | 403 => return Err("VOICE_CLOUD_AUTH"),
        429 => return Err("VOICE_CLOUD_BUSY"),
        200 => {}
        _ => return Err("VOICE_SYNTHESIS_FAILED"),
    }
    let response_limit = (WAV_LIMIT * 2) as u64;
    if response
        .content_length()
        .is_some_and(|n| n > response_limit)
    {
        return Err("VOICE_INVALID_AUDIO");
    }
    let mut chunks = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "VOICE_CLOUD_NETWORK")? {
        if (chunks.len() + chunk.len()) as u64 > response_limit {
            return Err("VOICE_INVALID_AUDIO");
        }
        chunks.extend_from_slice(&chunk);
    }
    audio_from_response(&chunks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubao_uses_persona_speaker_and_assembles_chunked_pcm() {
        let settings = SpeechSettings::default();
        assert!(settings.validate().is_ok());
        let binding = SpeechBinding {
            enabled: true,
            voice_id: "authorized-voice".into(),
            ..Default::default()
        };
        let body = request(&settings, &binding, "测试", 1.15);
        assert_eq!(body["req_params"]["speaker"], "authorized-voice");
        assert_eq!(body["req_params"]["text"], "测试");
        assert_eq!(body["req_params"]["audio_params"]["speech_rate"], 15);
        let wav = audio_from_response(
            br#"{"code":0,"data":"AQI="}
        {"code":0,"data":"AwQ="}{"code":20000000}"#,
        )
        .unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[44..], [1, 2, 3, 4]);
        assert!(audio_from_response(br#"{"code":0,"data":"AQI="}{"code":42}"#).is_err());
        assert!(audio_from_response(br#"{"code":0,"data":"xx!"}"#).is_err());
    }

    #[test]
    fn only_official_doubao_hosts_can_receive_the_key() {
        for endpoint in [
            "http://openspeech.bytedance.com/api/v3/tts/unidirectional",
            "https://user:pass@example.org/tts",
            "https://example.org/tts",
        ] {
            let settings = SpeechSettings {
                endpoint: endpoint.into(),
                ..Default::default()
            };
            assert_eq!(settings.validate(), Err("VOICE_CLOUD_SETTINGS"));
        }
    }
}
