# v0.1.6 双端界面、媒体与扫码优化

## 入口与使用

Windows 聊天右栏在清醒状态、精力与当前活动下方展示当前心情、心情强度、记录来源，以及熟悉、信任、好感、亲密和舒适五项进度。窗口较矮时，可在右栏内滚动查看。

| 功能 | 入口 |
| --- | --- |
| 记忆、日记、共同回忆、旧视频记录、数据库诊断和备份 | 设置 → 记忆 |
| 电脑出码、手机扫一扫、已配对设备 | 设置 → 同步 |
| 人格、称呼、对话模式和生成偏好 | 人格管理 → 当前人格 → 编辑人物设定 |
| 云端朗读 | 设置 → 语音 → 火山引擎 · 豆包语音 |
| 本机麦克风、转写和离线音色 | 设置 → 语音 → 本机语音输入与播放 |
| 看图、视频提问和生图 | 聊天输入区。手机先打开输入工具 |

聊天时，勾选「让 DeepSeek 看图」会把本次附件交给 `deepseek-flash`。关闭时图片留在本机。视频支持设备 WebView 能解码的文件，建议用 H.264 MP4。支持最长 5 分钟、128 MiB 的视频，抽取四张 JPEG 并附时间点和总时长。模型收到的材料限于抽样画面和聊天上下文。使用同一个 DeepSeek Key，看图和视频问答临时选用 Flash，文字对话继续按人格配置选择模型。[DeepSeek 视觉输入](https://api-docs.deepseek.com/guides/vision/)

生图需要可访问的 ComfyUI 和一个 SDXL `.safetensors` 检查点。在「设置 → API 配置」检测连接并保存模型，然后在聊天中输入描述，点击「生成图片」。Windows 可连 `http://127.0.0.1:8188`。Android 可填电脑在可信局域网内的地址。DeepSeek 处理当前绘图描述，ComfyUI 收到整理后的提示词并生成单张图片，预览保存到本机聊天。ComfyUI 原图也可在它的输出目录查看。聊天、记忆、同步和其他功能不依赖 ComfyUI。[ComfyUI 安装](https://github.com/Comfy-Org/ComfyUI) · [ComfyUI 服务接口](https://docs.comfy.org/development/comfyui-server/comms_routes)

豆包语音使用新版火山引擎 API Key 和已开通权限的音色 ID。选择语音合成 `seed-tts-2.0` 或声音复刻 `seed-icl-2.0`，为当前人格启用后保存并试听。豆包使用独立的系统凭据槽。可在电脑出码时单独授权分享配对配置，手机仍可自行选择是否让该人格使用豆包。播放云端语音时，朗读文本会发送到火山引擎。[豆包语音 HTTP API](https://docs.volcengine.com/docs/doubao-voice/unidirectional-streaming-text-to-speech-http?lang=zh)

## 开源工具核查

下载量是本轮核查时，表中所示发布版全部 GitHub 附件下载次数之和。

| 项目 | GitHub 收藏 | 发布附件下载 | 适用范围 |
| --- | ---: | ---: | --- |
| [Ollama](https://github.com/ollama/ollama) | 约 19 万 | [v0.40.19 约 277 万次](https://github.com/ollama/ollama/releases/tag/v0.40.19) | 可运行本机多模态模型，模型和推理服务需另装 |
| [llama.cpp](https://github.com/ggml-org/llama.cpp) | 约 14 万 | [v1.1.0 约 4.5 万次](https://github.com/ggml-org/llama.cpp/releases/tag/v1.1.0) | 本机运行受支持的多模态模型，需安装模型和推理程序 |
| [ComfyUI](https://github.com/Comfy-Org/ComfyUI) | 约 15 万 | [v0.47.0 约 5.7 万次](https://github.com/Comfy-Org/ComfyUI/releases/tag/v0.47.0) | 本机或可信局域网生图，提供队列和读取结果的 HTTP 接口 |

本版使用 DeepSeek 官方视觉输入，让用户只配现有 Key 就能看图和询问视频画面。官方模型列表当前提供文本输出。生图使用可选的 ComfyUI，DeepSeek 保留理解用户描述和整理提示词的职责。[DeepSeek 模型能力](https://api-docs.deepseek.com/api/list-models/)

## 扫码与升级

二维码改用适合二维码字母数字模式的紧凑格式。相同的一组配对数据在测试中从 121 × 121 减到 85 × 85 个码元。客户端优先扫描画面中央并定期扫描全帧。通过目标证书验证、一次性令牌校验和设备注册后，首轮数据在后台同步，界面显示真实同步进度。相机识别速度还受光照、对焦、屏幕尺寸和移动设备影响。

首次配对请将电脑和手机升级到同一版本。v0.1.6 手机也能扫描 v0.1.5 电脑的 JSON 格式连接码。原有配对身份和同步认证沿用现有协议。数据库仍为 schema 13。已存人设、聊天、记忆、日记和媒体保留原索引；新生成的图片和授权的抽样画面按本机媒体方式保存。
