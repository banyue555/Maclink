# MacLink

[English](./README.md) | **简体中文**

> **当前状态：Phase 1 已完成（项目开发中）**
>
> Phase 1 的全部任务（M1-01～M1-13）均已在 Windows 上验证通过：Windows Tauri 2 客户端（`win-client/`）可与本地 Mock Host（`mock-host/`）正常联调。Phase 2（macOS Swift Host，`mac-host/`）尚未开始，目前 MacLink 还不能连接真实 Mac。

MacLink 是一个软件 KVM：把 Windows 笔记本变成 Mac mini / MacBook 的显示器、键盘和鼠标。按一个热键即可在 Windows 与 macOS 之间切换，不需要 KVM 盒子、采集卡或云端中继。

- 官网：https://maclink.xyz （Pre-launch）
- Windows 本机项目目录：`D:\Projects\MacLink`
- 代码同步：本地目录 + 公开 GitHub 仓库 [banyue555/Maclink](https://github.com/banyue555/Maclink)

## 架构概览

```text
+--------------------------------------+        LAN / 点对点直连         +--------------------------------------+
|  macOS Host (Mac mini / MacBook)     | <=============================> |  Windows Client (机械革命极光 X)      |
|  Swift, macOS 14+                    |                                 |  Tauri 2 (Rust + WebView2/TypeScript) |
|                                      |   WebRTC Video (H.264/HEVC)     |                                      |
|  1. 虚拟显示器 2560×1600 (16:10)     | ------------------------------> |  1. 全屏播放，NVDEC 硬件解码          |
|  2. ScreenCaptureKit 抓屏            |                                 |  2. WH_KEYBOARD_LL 低级键盘钩子       |
|  3. VideoToolbox 硬件编码            |   WebRTC DataChannel            |  3. 热键切换 Windows ↔ macOS          |
|  4. CGEvent 注入键鼠                 | <-----------------------------> |  4. 剪贴板双向同步                    |
+--------------------------------------+   (input / control / clipboard) +--------------------------------------+
```

- 传输：局域网 WebRTC。信令走本机 WebSocket，不依赖公网 STUN/TURN。
- 发现：mDNS `_maclink._tcp.local`，失败时手动输入 `IP:port`。
- 鉴权：6 位配对码 + DTLS 指纹固定。
- 开发顺序：Harvey 目前还没有 Mac mini，所以先做 **Windows Tauri Client + 本地 Mock Host**，协议按 `docs/protocol.md` 对齐，之后再写真正的 macOS Host。

## 目录结构

当前已有：

```text
MacLink/
├── README.md
├── README.zh-CN.md
├── .gitignore
└── docs/
    ├── prd.md        # 产品需求、范围、里程碑、验收标准
    ├── protocol.md   # 两端必须共同遵守的协议（唯一事实来源）
    └── tasks.md      # 分阶段任务清单与验收标准
```

计划中的代码目录（尚未创建，由对应任务创建）：

```text
MacLink/
├── mock-host/        # Phase 1：本地测试用 Mock Host（Node.js 或 Rust）
├── win-client/       # Phase 1：Windows Tauri 2 客户端
└── mac-host/         # Phase 2：macOS 14+ Swift Host
```

## 如何配合 Codex 使用 docs/

1. 开工前先读 `README.md`（或 `README.zh-CN.md`），再读 `docs/prd.md`、`docs/protocol.md`、`docs/tasks.md`。
2. 每次只做一个 `docs/tasks.md` 里的任务（例如 `M1-03`），并先读该任务列出的前置文档。
3. 涉及网络消息、键鼠事件、剪贴板、状态机的实现，一律以 `docs/protocol.md` 为准。两端不得各自发明字段。
4. 如果实现必须偏离协议：先改 `docs/protocol.md`（并提升协议版本或记录变更），再改代码。不要只改一端。
5. 完成任务后，按该任务的验收标准自测，并在 `docs/tasks.md` 勾选对应项，写一句实际验证结果。没跑过的不要标完成。
6. 小步闭环：计划 → 编码 → 测试/评审 → 更新任务状态，再进入下一个任务。

## 文档状态

- `docs/` 为起草版本，供 Codex 直接读取。协议中的端口、超时、二进制布局是本草案的约定值，实现时如需调整，改文档并同步两端。
