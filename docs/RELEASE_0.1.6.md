## 这次更新

- Windows 聊天右栏下方新增当前心情、心情强度、记录来源，以及熟悉、信任、好感、亲密和舒适五项关系进度。上方继续显示清醒状态、精力与当前活动。
- 双端将记忆、日记、备份与扫码分别归入「设置 → 记忆」和「设置 → 同步」。聊天偏好和人物设定统一放在「人格管理」。桌面按钮默认显示边框，悬停反馈从指针进入的位置展开。
- 图片获授权后由 DeepSeek Flash 直接查看。视频在设备上抽取四张 JPEG 后交给 Flash。可选连接 ComfyUI 生图，语音设置支持火山引擎豆包的语音合成。
- 同一份配对数据的二维码由测试中的 121 × 121 缩为 85 × 85 个码元。身份认证完成后首轮同步在后台继续。

## 下载与升级

- Windows 10/11 x64 安装器为 `DeepSeek-Niang_0.1.6_windows-x64-setup.exe`。退出旧程序后运行安装器可原地升级。安装器延续未做 Authenticode 签名的分发方式，可按 `SHA256SUMS.txt` 核对下载文件。
- Android 10 及以上 ARM64 安装包为 `DeepSeek-Niang_0.1.6_android-arm64.apk`。包名仍为 `io.local.deepseekcompanion`，沿用 v0.1.5 的证书，版本代码 1017。直接在旧版上安装可保留原数据。
- 安装包的源码提交、原生验证范围及仍需设备实测的项目见随包上传的 `BUILD-RESULTS.json` 和 `TEST-REPORT.md`。[功能与配置](https://github.com/Lyuu508/DeepSeek-Niang/blob/v0.1.6/docs/V016_OPTIMIZATION.md)
