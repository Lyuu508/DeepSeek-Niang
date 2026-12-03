//! Build DeepSeek Flash vision parts only for the explicitly authorized user turn.
use companion_core::chat_images::{ChatImage, VisualTurn};
use serde_json::{Value, json};

pub(crate) fn parts(media: &VisualTurn, images: &[ChatImage]) -> Vec<Value> {
    let mut input = Vec::new();
    if let VisualTurn::Video { duration_ms, .. } = media {
        input.push(json!({"type":"text","text":format!(
            "视频时长 {:.1} 秒。以下是按时间顺序抽取的 {} 张静帧。请只根据这些画面作答，注明时间点和采样局限。没有提供音频、字幕或完整视频。",
            f64::from(*duration_ms) / 1000.0, images.len()
        )}));
    }
    for (index, image) in images.iter().enumerate() {
        if let VisualTurn::Video { times_ms, .. } = media {
            input.push(json!({"type":"text","text":format!("画面时间 {:.2} 秒",f64::from(times_ms[index])/1000.0)}));
        }
        input.push(json!({"type":"image_url","image_url":{
            "url":format!("data:image/jpeg;base64,{}", image.jpeg),"detail":"high"
        }}));
    }
    input
}
