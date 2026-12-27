# MacLink 产品需求文档（PRD）

版本：v0.1 草案  
依据：`/workspace/macmini-win-kvm-plan.md`，并与官网 https://maclink.xyz 的公开表述保持一致。  
协议细节见 `docs/protocol.md`，任务拆分见 `docs/tasks.md`。

## 1. 产品定位

MacLink 是轻量软件 KVM：Windows 笔记本充当 Mac 的显示器、键盘和鼠标。两端在本地直连，一个全局热键在 Windows 与 macOS 之间切换。

- 不需要硬件 KVM、HDMI 采集卡或第二块显示器。
- 画面、键鼠和剪贴板只走本地连接，不经过云端中继。
- 当前阶段：Pre-launch。官网延迟数字（有线约 2–5 ms，热点约 8–15 ms）是设计目标，不是实测结果。

## 2. 目标硬件

### 2.1 Windows Client：机械革命极光 X

| 项目 | 结论 |
| --- | --- |
| 屏幕 | 16"，2560×1600，16:10，高刷 |
| USB-C | 常规版后置与左侧均为 10Gbps 全功能 USB-C（PD + DP 输出），**不支持雷电 4 / USB4**。仅 2026 极光 X 潮玩版有 1 个雷电 4。因此不能依赖雷电网桥直连。 |
| 有线网络 | 自带千兆 RJ45 |
| 显卡 | NVIDIA RTX 独显，NVDEC 可硬件低延迟解码 H.264 / HEVC |
| 系统 | Windows，客户端为 Tauri 2（Rust + WebView2 / TypeScript） |

### 2.2 macOS Host：Mac mini / MacBook

- macOS 14+，Swift 原生后台常驻应用。
- 技术：虚拟显示器、ScreenCaptureKit、VideoToolbox、CGEvent、Network.framework。
- Harvey 目前手头没有 Mac mini。在买到真机之前，开发以 Windows 上的 Mock Host 为准。

### 2.3 连接方式（同一套软件兼容）

程序统一走局域网 IP + mDNS。按稳定性：

1. **点对点网线（推荐）**：USB 千兆网卡 + 普通网线直连 Mac，两端手动固定 IP（例如 `10.10.0.1` / `10.10.0.2`），绕开校园网客户端隔离。设计目标延迟 2–5 ms。笔记本原网口可继续上校园网。
2. **笔记本 5GHz 移动热点**：零额外硬件。Mac 连笔记本热点。设计目标延迟 8–15 ms。
3. **同一路由器 / 交换机**：mDNS 自动发现。延迟取决于网络。

宿舍校园网可能有 AP 隔离，不能假设两台设备互相可达。

## 3. 核心功能与体验

### 3.1 低延迟画面串流

- Host 用 ScreenCaptureKit 以 60 fps 捕获（可配置 120 fps）。
- VideoToolbox 实时编码：`RealTime = true`，禁用 B 帧（`AllowFrameReordering = false`）。
- 优先 H.264 High Profile，码率约 15–40 Mbps；有线可更高。HEVC 作为可选。
- 客户端刚连接或丢包时，Host 按需强制 IDR。
- Windows 全屏播放，左上角叠加实时 FPS 与延迟（ms）。
- MVP 传输方案：局域网 WebRTC，由 WebView2/Chromium 硬件解码。
- 进阶方案（非 v1 必做）：Rust 侧用 wgpu + Media Foundation / NVDEC 直接解 H.264 NAL。

### 3.2 键鼠接管

- 进入 Mac 模式后，窗口无边框全屏置顶。
- Rust 使用 Win32 `WH_KEYBOARD_LL` 低级键盘钩子，拦截 `Alt+Tab`、`Win`、`Win+Space` 等，不让 Windows 响应，改为发给 Mac。
- 钩子回调里禁止耗时操作，只做判断并投递。
- 默认键位：`Left Win` ↔ `Command`，`Left Alt` ↔ `Option`，`Ctrl` ↔ `Control`。可自定义。
- 可选「Windows 习惯模式」：把 `Ctrl+C/V/A/Z` 映射为 `Cmd+C/V/A/Z`。
- 鼠标：日常用绝对坐标；按住右键拖拽或 3D/游戏场景可切相对位移。滚轮可单独反转（自然滚动）。
- Mac 端用 `CGEvent` 注入。首次运行需引导开启「辅助功能」和「屏幕录制」权限。

### 3.3 切换热键与紧急释放

- 切换热键默认 `Ctrl+Alt+Space`（可另支持双击 `Right Ctrl`，非必须）。
  - Windows → Mac：拉起置顶全屏 Mac 窗口，开启键盘钩子并聚焦。
  - Mac → Windows：隐藏 Mac 窗口，释放钩子，焦点回到切走前的 Windows 窗口。
- 紧急释放：`Ctrl+Alt+Esc` 强制释放钩子并退出全屏，防止调试时键盘锁死。此热键必须始终有效。

### 3.4 配对与发现

- Host 启动时给出局域网地址和 **6 位配对码**。
- mDNS 服务类型 `_maclink._tcp.local` 自动发现；发现失败时手动输入 `IP:port`。
- 即使在局域网，也必须配对码 + 本地加密（WebRTC DTLS，信令侧按协议约定），防止同一局域网其他设备连上。

### 3.5 剪贴板双向同步

- Mac：轮询 `NSPasteboard.changeCount`，约 300 ms。
- Windows：`AddClipboardFormatListener`。
- 同步纯文本和 PNG 图片。
- 用内容哈希去重，避免两端来回同步形成死循环。

### 3.6 无头显示

- Mac mini 不接显示器时，可能没有画面或锁在 1080p 16:9，放到 2560×1600 16:10 上会出现黑边。
- MVP：用 BetterDisplay 建 2560×1600（或 1920×1200 HiDPI）16:10 虚拟屏并设为主屏，或使用 HDMI 欺骗器。
- 进阶：Host 集成 `CGVirtualDisplay` 私有 API，按客户端上报分辨率创建虚拟屏。需要处理签名限制，不作为 v1 前置条件。

## 4. v1 不做的事

- 公网远程控制、云中继、STUN/TURN 穿透。
- 文件传输、拖放文件。
- 多客户端同时控制同一台 Host。
- 在 macOS FileVault / 登录界面注入键鼠（纯用户态做不到）。重启后首次解锁可临时用系统「屏幕共享」。
- 音频回传：放到稳定打磨阶段，不阻塞画面和键鼠。
- 自研虚拟显示器驱动：v1 用 BetterDisplay 或 HDMI 欺骗器。
- 原生 wgpu 解码管线：v1 用 WebRTC + WebView2。
- 移动端客户端。

## 5. 分阶段里程碑

原方案按「先有 Mac 再跑画面」排列。因目前没有 Mac mini，实施顺序调整为：先在 Windows 上用 Mock Host 把客户端和协议跑通。

| 阶段 | 目标 | 是否需要 Mac mini |
| --- | --- | --- |
| Phase 0 | 锁定仓库与 `docs/`（PRD、协议、任务） | 否 |
| Phase 1 | Mock Host + Windows Tauri 2 Client MVP：连接、配对、测试画面、输入事件回显、剪贴板往返、热键与紧急释放的客户端行为 | 否 |
| Phase 2 | macOS Swift Host：虚拟屏、抓屏编码、CGEvent 注入、剪贴板、mDNS、防休眠 | 是 |
| Phase 3 | 性能与打磨：重连、开机自启、码率自适应、音频回传、延迟优化 | 是（真机联调） |

Phase 1 对应原方案 Phase 1–3 中可以在 Windows 上验证的部分。原方案里的「Mac 抓屏推流」放到 Phase 2。

## 6. 验收标准

### Phase 1（Windows + Mock Host，无需 Mac mini）

1. 在 Windows 上能启动 Mock Host 和 Tauri 客户端。
2. 客户端能通过手动 `IP:port` 连上 Mock Host；若本机 mDNS 可用，也能发现 `_maclink._tcp.local`。
3. 错误的 6 位配对码被拒绝；正确配对码后建立 WebRTC，并看到 2560×1600 测试画面。
4. 画面上能看到 FPS；能看到基于心跳或 ping 的延迟读数。
5. 在 Mac 模式下，键盘、鼠标移动、按键、滚轮事件被 Mock Host 记录，字段符合 `docs/protocol.md`。
6. `Ctrl+Alt+Space` 能在窗口模式与全屏 Mac 模式之间切换。
7. `Ctrl+Alt+Esc` 能释放键盘钩子并退出全屏，之后 Windows 快捷键恢复正常。
8. 客户端发出的文本或 PNG 剪贴板，Mock Host 能原样回传，且相同哈希不会循环同步。
9. 断开 Mock Host 后，客户端进入重连；恢复后能重新连上，或在超时后进入 Disconnected 并给出可读错误。

### Phase 2（macOS Host，需要 Mac）

1. Host 启动后输出 IP 与 6 位配对码，并发布 mDNS。
2. Windows 客户端全屏看到 Mac 桌面，目标 2560×1600@60fps，叠加 FPS 与延迟。
3. 笔记本键盘和触控板能操作 Mac；`Win` 表现为 `Command`，`Alt` 表现为 `Option`。
4. `Alt+Tab`、`Win` 在 Mac 模式下不触发 Windows。
5. 文本和 PNG 剪贴板可双向同步。
6. Host 运行期间系统不自动休眠。

### Phase 3

1. 短暂断网后自动重连，无需重新输入配对码（会话仍有效时）。
2. 可配置开机自启。
3. 码率能随链路状况调整。
4. 音频回传若纳入本阶段，单独验收，不阻塞前三项。

## 7. 稳定性约定

- 局域网也必须鉴权。
- 钩子回调不做耗时操作。
- 始终保留 `Ctrl+Alt+Esc`。
- Mac 建议开启自动登录，避免重启后停在登录界面导致 Host 无法运行。
