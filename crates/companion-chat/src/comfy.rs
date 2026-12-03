//! Local ComfyUI image generation with a bounded graph of built-in nodes.
use base64::{Engine, engine::general_purpose::STANDARD};
use companion_core::chat_images::ChatImage;
use reqwest::{Client, Response, Url, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;
use uuid::Uuid;

const OUTPUT_LIMIT: usize = 240 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub endpoint: String,
    pub checkpoint: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            endpoint: "http://127.0.0.1:8188".into(),
            checkpoint: String::new(),
        }
    }
}

impl Settings {
    fn url(&self) -> Result<Url> {
        let endpoint = Url::parse(&self.endpoint).map_err(|_| "IMAGE_GENERATOR_SETTINGS")?;
        let name = endpoint.host_str().unwrap_or("").trim_matches(['[', ']']);
        let local = name == "localhost"
            || name
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| match ip.to_canonical() {
                    std::net::IpAddr::V4(ip) => ip.is_loopback() || ip.is_private(),
                    std::net::IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local(),
                });
        if !local
            || !matches!(endpoint.scheme(), "http" | "https")
            || endpoint.path() != "/"
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || self.endpoint.len() > 180
        {
            return Err("IMAGE_GENERATOR_SETTINGS");
        }
        Ok(endpoint)
    }

    pub fn validate(&self) -> Result<()> {
        self.url()?;
        if self.checkpoint.len() > 160
            || !self.checkpoint.ends_with(".safetensors")
            || self.checkpoint.contains("..")
            || self
                .checkpoint
                .chars()
                .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | ':'))
        {
            return Err("IMAGE_GENERATOR_SETTINGS");
        }
        Ok(())
    }
}

fn client() -> Result<Client> {
    Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "IMAGE_GENERATOR_OFFLINE")
}

async fn bounded(mut response: Response, limit: usize) -> Result<Vec<u8>> {
    if !response.status().is_success()
        || response.content_length().is_some_and(|n| n > limit as u64)
    {
        return Err("IMAGE_GENERATOR_RESPONSE");
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "IMAGE_GENERATOR_OFFLINE")?
    {
        if bytes.len() + chunk.len() > limit {
            return Err("IMAGE_GENERATOR_RESPONSE");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn json_response(response: Response) -> Result<Value> {
    serde_json::from_slice(&bounded(response, 256 * 1024).await?)
        .map_err(|_| "IMAGE_GENERATOR_RESPONSE")
}

pub async fn checkpoints(settings: &Settings) -> Result<Vec<String>> {
    let endpoint = settings.url()?;
    let response = client()?
        .get(
            endpoint
                .join("models/checkpoints")
                .map_err(|_| "IMAGE_GENERATOR_SETTINGS")?,
        )
        .send()
        .await
        .map_err(|_| "IMAGE_GENERATOR_OFFLINE")?;
    let names = json_response(response).await?;
    let mut result = Vec::new();
    for name in names
        .as_array()
        .ok_or("IMAGE_GENERATOR_RESPONSE")?
        .iter()
        .take(128)
    {
        let Some(name) = name.as_str() else {
            continue;
        };
        let config = Settings {
            endpoint: settings.endpoint.clone(),
            checkpoint: name.into(),
        };
        if config.validate().is_ok() {
            result.push(config.checkpoint);
        }
    }
    Ok(result)
}

fn workflow(checkpoint: &str, prompt: &str, prefix: &str, seed: u32) -> Value {
    json!({
        "1": {"class_type":"CheckpointLoaderSimple","inputs":{"ckpt_name":checkpoint}},
        "2": {"class_type":"CLIPTextEncode","inputs":{"clip":["1",1],"text":prompt}},
        "3": {"class_type":"CLIPTextEncode","inputs":{"clip":["1",1],"text":"blurry, low quality"}},
        "4": {"class_type":"EmptyLatentImage","inputs":{"width":768,"height":768,"batch_size":1}},
        "5": {"class_type":"KSampler","inputs":{"model":["1",0],"positive":["2",0],"negative":["3",0],"latent_image":["4",0],
            "seed":seed,"steps":24,"cfg":6.5,"sampler_name":"euler","scheduler":"normal","denoise":1.0}},
        "6": {"class_type":"VAEDecode","inputs":{"samples":["5",0],"vae":["1",2]}},
        "7": {"class_type":"SaveImage","inputs":{"images":["6",0],"filename_prefix":prefix}}
    })
}

fn output_filename<'a>(entry: &'a Value, prefix: &str) -> Result<Option<&'a str>> {
    if entry["status"]["status_str"].as_str() == Some("error") {
        return Err("IMAGE_GENERATOR_FAILED");
    }
    let Some(image) = entry["outputs"]["7"]["images"]
        .as_array()
        .and_then(|images| images.first())
    else {
        return Ok(None);
    };
    let name = image["filename"]
        .as_str()
        .ok_or("IMAGE_GENERATOR_RESPONSE")?;
    if !name.starts_with(prefix)
        || !name.ends_with(".png")
        || name.len() > 100
        || !name
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b"_.-".contains(&ch))
        || image["subfolder"].as_str() != Some("")
        || image["type"].as_str() != Some("output")
    {
        return Err("IMAGE_GENERATOR_RESPONSE");
    }
    Ok(Some(name))
}

pub async fn generate(settings: &Settings, prompt: &str) -> Result<ChatImage> {
    settings.validate()?;
    let endpoint = settings.url()?;
    let client = client()?;
    let job = Uuid::new_v4();
    let prefix = format!("DeepSeekNiang_{}", job.simple());
    let seed = u32::from_le_bytes(job.as_bytes()[..4].try_into().expect("UUID has 16 bytes"));
    let response = client
        .post(
            endpoint
                .join("prompt")
                .map_err(|_| "IMAGE_GENERATOR_SETTINGS")?,
        )
        .json(&json!({"prompt":workflow(&settings.checkpoint, prompt, &prefix, seed)}))
        .send()
        .await
        .map_err(|_| "IMAGE_GENERATOR_OFFLINE")?;
    let queued = json_response(response).await?;
    let id = Uuid::parse_str(
        queued["prompt_id"]
            .as_str()
            .ok_or("IMAGE_GENERATOR_RESPONSE")?,
    )
    .map_err(|_| "IMAGE_GENERATOR_RESPONSE")?
    .to_string();
    let history = endpoint
        .join(&format!("history/{id}"))
        .map_err(|_| "IMAGE_GENERATOR_SETTINGS")?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(180);
    let filename = loop {
        let response = client
            .get(history.clone())
            .send()
            .await
            .map_err(|_| "IMAGE_GENERATOR_OFFLINE")?;
        let state = json_response(response).await?;
        if let Some(filename) = output_filename(&state[&id], &prefix)? {
            break filename.to_owned();
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("IMAGE_GENERATOR_TIMEOUT");
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    let mut url = endpoint
        .join("view")
        .map_err(|_| "IMAGE_GENERATOR_SETTINGS")?;
    url.query_pairs_mut()
        .append_pair("filename", &filename)
        .append_pair("type", "output")
        .append_pair("preview", "jpeg;68");
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|_| "IMAGE_GENERATOR_OFFLINE")?;
    let bytes = bounded(response, OUTPUT_LIMIT).await?;
    let image = ChatImage {
        name: "ComfyUI 生成图片".into(),
        jpeg: STANDARD.encode(bytes),
    };
    image.jpeg_bytes().map_err(|_| "IMAGE_GENERATOR_RESPONSE")?;
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_is_bounded_and_output_belongs_to_the_current_job() {
        let graph = workflow("sdxl.safetensors", "paint one cat", "DeepSeekNiang_abc", 0);
        assert_eq!(graph["4"]["inputs"]["batch_size"], 1);
        assert_eq!(graph["2"]["inputs"]["text"], "paint one cat");
        let make = |filename| json!({"outputs":{"7":{"images":[{"filename":filename,"subfolder":"","type":"output"}]}}});
        assert_eq!(
            output_filename(&make("DeepSeekNiang_abc_00001_.png"), "DeepSeekNiang_abc"),
            Ok(Some("DeepSeekNiang_abc_00001_.png"))
        );
        assert!(output_filename(&make("../foo.png"), "DeepSeekNiang_abc").is_err());
    }

    #[test]
    fn accepts_only_local_comfyui_and_safe_checkpoint_names() {
        for endpoint in [
            "http://192.168.1.8:8188",
            "http://127.0.0.1:8188",
            "http://[fd00::2]:8188",
        ] {
            assert!(
                Settings {
                    endpoint: endpoint.into(),
                    checkpoint: "sdxl.safetensors".into()
                }
                .validate()
                .is_ok()
            );
        }
        for endpoint in [
            "https://example.org",
            "http://169.254.169.254",
            "http://user@localhost:8188",
            "http://localhost/private",
        ] {
            assert!(
                Settings {
                    endpoint: endpoint.into(),
                    checkpoint: "sdxl.safetensors".into()
                }
                .validate()
                .is_err()
            );
        }
        assert!(
            Settings {
                checkpoint: "../sdxl.safetensors".into(),
                ..Settings::default()
            }
            .validate()
            .is_err()
        );
    }
}
