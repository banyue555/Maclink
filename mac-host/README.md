# MacLink macOS Host (`mac-host/`)

> 当前状态：**Phase 2 M2-01 / M2-02 骨架与协议核心模块已完成，macOS CI 持续验证通过**；ScreenCaptureKit 抓屏编码、WebRTC 媒体/DataChannel 传输、CGEvent 注入、NSPasteboard 轮询与防休眠仍待 macOS 14+ 真机环境联调。

## 1. 环境要求与编译测试（macOS 14+）

- macOS 14.0（Sonoma）或更高版本
- Swift 5.9+（Xcode 15+ 或 Command Line Tools）
- 零第三方包依赖（仅使用 `Foundation`、`CryptoKit`、`Darwin` 等系统框架），可直接用 Swift Package Manager 编译和测试：

```bash
cd mac-host
swift build
swift test
swift run MacLinkHostCLI --print-once
```

`MacLinkHostCLI` 启动时会：
1. 探测本机局域网 IPv4 地址（无活动网卡时回退到 `127.0.0.1`）；
2. 生成本次启动专属的 6 位数字配对码（每次启动随机变化）；
3. 打印信令监听地址（默认 `47820`，路径 `/maclink/v1/signal`）与 `proto = 1` 骨架提示。

### 已实现的 `MacLinkHostCore` 模块（对齐 `docs/protocol.md` `proto = 1`）

- **`Protocol.swift`**：信令信封与消息结构（`SignalEnvelope`、`ClientHello`、`HostHello`、`PairRequest`、`PairAck`、`SDPPayload`、`ICECandidatePayload`、`HeartbeatPayload`、`ErrorCode`、`ErrorPayload`）。
- **`PairingSession.swift`**：6 位数字随机配对码生成器（`PairingCodeGenerator`）与内存态会话令牌表（`SessionStore`，重启自动失效）。
- **`InputCodec.swift`**：`input` DataChannel 小端序二进制编解码器（`key`、`mouse_move`、`mouse_button`、`scroll`，校验长度/版本/保留位/非有限浮点数，已与 `mock-host` 测试向量交叉对齐）。
- **`ClipboardDedup.swift`**：基于 `CryptoKit.SHA256` 的文本与 PNG 剪贴板哈希校验及防循环去重器（支持 `A -> B -> A` 切换）。
- **`SignalingHandler.swift`**：纯 Swift 6 `Sendable` 安全的 `proto = 1` 信令状态机（版本校验 `unsupported_version`、`session_token` 免重输重连与重启失效拒绝、6 位配对码校验与 5 次失败 60 秒锁定、`sdp_answer` / `ice_candidate` / `heartbeat` 处理）。
- **`NetworkInfo.swift`**：本机局域网 IPv4 地址探测。

### 尚未实现（需 macOS 14+ 真机硬件验证）

- ScreenCaptureKit 60 fps 抓屏与 VideoToolbox H.264 实时硬编码（M2-03）
- WebSocket 监听、mDNS 广播与 WebRTC PeerConnection 媒体/DataChannel（M2-04 真机部分）
- CGEvent 键鼠注入与辅助功能/录屏权限引导（M2-05）
- `NSPasteboard` 轮询与 `IOPMAssertionCreateWithName` 防休眠（M2-06 真机部分）

---

## 2. M2-02 虚拟显示准备指南（2560×1600 16:10 主屏）

无头 Mac mini 在未接显示器时，macOS 默认会回退到低分辨率或锁在 1080p 16:9，导致 AuroraX（2560×1600 16:10）画面留黑边或发糊。参考 `docs/prd.md` 第 3.6 节，推荐使用下面任一方案准备 **2560×1600（16:10）主屏**（`CGVirtualDisplay` 不作为必做项）：

### 方案 A：BetterDisplay（软件虚拟屏，推荐）

1. 在 Mac 上安装 [BetterDisplay](https://github.com/waydabber/BetterDisplay)（支持 macOS 14+ Apple Silicon）。
2. 打开 BetterDisplay → **Create New Virtual Screen**（创建虚拟显示器）：
   - 宽高比选择 **16:10**；
   - 分辨率配置为 **2560×1600**（如需 HiDPI 清晰文字，可开启 HiDPI 并设逻辑分辨率 1280×800 / 原生像素 2560×1600，按实际观感二选一）；
   - 刷新率设为 **60 Hz**；
   - 勾选 **Connect on startup / 自动连接**，避免重启后丢失虚拟屏。
3. 打开 **系统设置 → 显示器**，确认虚拟屏已设为**主显示器**，分辨率为 `2560×1600`（16:10）。
4. 后续在 M2-03（ScreenCaptureKit）运行时，确认抓取目标为该 16:10 虚拟屏，而非 1080p 16:9 回退屏。

### 方案 B：HDMI 欺骗器（硬件方案，无软件依赖）

1. 购买支持 **4K / EDID 2560×1600@60Hz** 的 HDMI 显卡欺骗器（注意避开仅支持 1080p 16:9 的廉价型号），插入 Mac mini 的 HDMI 口。
2. 首次插上后在 **系统设置 → 显示器** 中按住 `Option` 键点击分辨率列表，选择 **2560×1600**（60 Hz）；若系统未列出 16:10 选项，可配合 BetterDisplay 覆写自定义 EDID 分辨率。
3. 拔掉实体显示器、重启 Mac mini 后，验证系统仍自动保持 2560×1600 16:10 主屏。

### 验收要点（待真机执行）

- 在真实 Mac mini / MacBook（macOS 14+）上确认抓取画面为 16:10（2560×1600），而不是被锁在 1920×1080（16:9）。
