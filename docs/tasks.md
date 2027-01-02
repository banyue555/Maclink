# MacLink 任务清单

给 Codex 的轻量模块化清单。一次只做一个任务。完成并按验收标准实际验证后，再勾选。

状态标记：`[ ]` 未完成，`[x]` 已验证完成。

阅读顺序：`README.md` → `docs/prd.md` → `docs/protocol.md` → 本文件。

当前约束：Harvey 还没有 Mac mini。Phase 1 必须能只在 Windows 上完成。Windows 本机目录约定为 `D:\Projects\MacLink`。

## Phase 0：锁定仓库与文档

- [x] **M0-01** 确认文档基线
  - 模块/路径：`README.md`、`docs/prd.md`、`docs/protocol.md`、`docs/tasks.md`
  - 前置阅读：上述四个文件
  - 交付物：四份文档在仓库中就位，内容互相不冲突
  - 验收：四个文件存在；协议版本均为 `proto = 1`；Phase 1 明确不依赖 Mac mini

- [x] **M0-02** 初始化本地 Git 仓库（不推送，除非 Harvey 明确要求）
  - 模块/路径：仓库根目录
  - 前置阅读：`README.md`
  - 交付物：本地 git 仓库、`.gitignore`（忽略 `node_modules`、`target`、构建产物、密钥）
  - 验收：`git status` 可用；未执行 push；未创建远程仓库，除非另有明确授权

## Phase 1：Mock Host + Windows Tauri 2 Client MVP

本阶段全部可在 Windows 完成。

- [x] **M1-01** 建立目录骨架
  - 模块/路径：`mock-host/`、`win-client/`
  - 前置阅读：`README.md`、`docs/tasks.md`
  - 交付物：两个子项目的空骨架和各自 README 运行说明
  - 验收：目录存在；说明里写清安装与启动命令

- [x] **M1-02** Mock Host 信令与配对
  - 模块/路径：`mock-host/`
  - 前置阅读：`docs/protocol.md` 第 3–7、13 节
  - 交付物：WebSocket 信令服务，默认端口 `47820`，路径 `/maclink/v1/signal`
  - 验收：启动日志打印地址和测试配对码；错误配对码返回 `pair_ack.ok = false`；正确配对码返回 `session_token` 与 DTLS 指纹；未知版本返回 `unsupported_version`

- [x] **M1-03** Mock Host 测试画面
  - 模块/路径：`mock-host/`
  - 前置阅读：`docs/protocol.md` 第 5、8、13 节
  - 交付物：配对后发出 `sdp_offer`，推送 2560×1600 H.264 测试图案，画面含帧计数或时间戳
  - 验收：用符合协议的客户端或测试页能看到持续更新的测试画面

- [x] **M1-04** Mock Host 输入回显与剪贴板往返
  - 模块/路径：`mock-host/`
  - 前置阅读：`docs/protocol.md` 第 8–11、13 节
  - 交付物：三条 DataChannel；解析 `input` 二进制并打日志，回 `input_echo`；剪贴板原样回传
  - 验收：发送一条 key、mouse_move、mouse_button、scroll 后日志字段与协议一致；文本和 PNG 剪贴板往返内容与哈希一致；相同哈希不循环

- [x] **M1-05** Tauri 2 客户端壳与连接界面
  - 模块/路径：`win-client/`
  - 前置阅读：`docs/prd.md`、`docs/protocol.md` 第 2–4 节
  - 交付物：Tauri 2 窗口；可输入 `IP:port` 和 6 位配对码；显示连接状态
  - 验收：Windows 上能启动；能连到本机 Mock Host；状态文字对应用户可理解的状态机名称

- [x] **M1-06** 客户端发现
  - 模块/路径：`win-client/`
  - 前置阅读：`docs/protocol.md` 第 2 节
  - 交付物：浏览 `_maclink._tcp.local`，并保留手动 IP 入口
  - 验收：mDNS 可用时列出 Mock Host；mDNS 不可用时手动 `IP:port` 仍能连接

- [x] **M1-07** 客户端配对、信令与画面
  - 模块/路径：`win-client/`
  - 前置阅读：`docs/protocol.md` 第 4–8、12 节
  - 交付物：`hello`、配对、SDP/ICE、指纹核对、全屏或窗口内播放测试画面
  - 验收：正确配对后看到 Mock Host 测试画面；错误配对码不能进入画面；指纹不一致时断开并提示

- [x] **M1-08** FPS 与延迟叠加
  - 模块/路径：`win-client/`
  - 前置阅读：`docs/prd.md` 第 3.1 节、`docs/protocol.md` 第 10.2 节
  - 交付物：画面角落显示 FPS 和基于 `ping`/`pong` 的延迟 ms
  - 验收：连接 Mock Host 后两个数字持续更新

- [x] **M1-09** 键鼠捕获与编码
  - 模块/路径：`win-client/src-tauri/`
  - 前置阅读：`docs/protocol.md` 第 9 节
  - 交付物：Mac 模式下采集键盘和鼠标，按协议二进制经 `input` 发送；默认 Win→Command、Alt→Option
  - 验收：Mock Host 日志或 `input_echo` 能看到对应事件；`Ctrl+Alt+Space` 和 `Ctrl+Alt+Esc` 不作为普通按键发给 Host

- [x] **M1-10** 低级键盘钩子与热键
  - 模块/路径：`win-client/src-tauri/`
  - 前置阅读：`docs/prd.md` 第 3.2–3.3 节
  - 交付物：`WH_KEYBOARD_LL`；`Ctrl+Alt+Space` 切换 Mac 模式；`Ctrl+Alt+Esc` 紧急释放
  - 验收：Mac 模式下 `Alt+Tab`、`Win` 不触发 Windows；`Ctrl+Alt+Space` 能退出并回到之前的 Windows 焦点；`Ctrl+Alt+Esc` 释放钩子并退出全屏后，Windows 快捷键恢复。钩子回调中无阻塞操作

- [x] **M1-11** 客户端剪贴板
  - 模块/路径：`win-client/`
  - 前置阅读：`docs/protocol.md` 第 11 节
  - 交付物：`AddClipboardFormatListener`；文本与 PNG 经 `clipboard` 发送并接收回传
  - 验收：复制文本后 Mock Host 回传一致；PNG 往返一致；不会因回传再次发送形成循环

- [x] **M1-12** 状态机与重连
  - 模块/路径：`win-client/`、`mock-host/`
  - 前置阅读：`docs/protocol.md` 第 12 节
  - 交付物：实现 `Idle -> Discovering -> Pairing -> Signaling -> Connected -> Reconnecting -> Disconnected`
  - 验收：断开 Mock Host 后进入 `Reconnecting`；在时限内恢复 Mock Host 后回到 `Connected`；超时进入 `Disconnected`，钩子被释放，界面有错误说明

- [x] **M1-13** Phase 1 联调记录
  - 模块/路径：`docs/tasks.md`
  - 前置阅读：`docs/prd.md` 第 6 节 Phase 1
  - 交付物：逐条对照 PRD Phase 1 验收标准的结果记录
  - 验收：9 条标准均有通过或失败说明；失败项不得标为完成

### 当前已核实进度记录（更新于 2027-01-02，北京时间）

- **Phase 0（M0-01～M0-02）**：已完成并核实。
- **Mock Host（M1-01～M1-04）**：已合并至 `main`，`npm.cmd run build` 与 `npm.cmd test`（**13/13 PASS**）通过。
- **Windows Tauri 2 Client 桌面实机验收（AuroraX，2027-01-01 18:48–18:55 北京时间）**：
  - **已通过并勾选**：**M1-05、M1-06、M1-07、M1-08、M1-11、M1-12**。
  - **实测发现并已修复 Bug**：断线重连循环中 `win-client/src/session.ts` 与 `win-client/src/bridge.ts` 将 `performance.now() - t0` 浮点数直接传给 Rust `u64` 命令 `reconnect_delay`，导致第 1 次重连失败后抛出 `invalid type: floating point, expected u64` 并中止重试。已改为 `Math.max(0, Math.round(...))`，重跑 `pnpm typecheck`、`pnpm build`、`cargo check`（0 warning）与 `cargo test`（**63/63 PASS**）并实机复测通过。
  - **PRD 第 6 节 Phase 1 9 条验收标准实测对照**：
    1. **启动 Mock Host 与 Tauri 客户端**：**通过**（`mock-host` 监听 `47820`，Tauri 2 窗口正常启动并显示状态机徽标）。
    2. **手动 `IP:port` 与 mDNS 发现**：**通过**（mDNS 自动发现 `MacLink AuroraX - 172.18.0.1:47820`；手动 `127.0.0.1:47820` 连接正常）。
    3. **错误/正确配对码、WebRTC 与 2560×1600 画面**：**通过**（错误码 `999999` 被拒绝并提示 `bad_code`；正确码 `042681` 通过 DTLS 指纹校验，三条 DataChannel 打开，`<video>` 实测解码 `2560×1600` 动态测试画面，帧数 `98 -> 202`，仅 1 丢帧；指纹不一致断开分支由 `cargo test` 单元测试覆盖）。
    4. **FPS 与延迟叠加**：**通过**（左上角实时显示并持续更新：T1 `FPS 44 / Ping 63.1 ms` → T2 `FPS 42 / Ping 3.7 ms`，分辨率标签 `2560x1600 2560x1600@60 H264 25 Mbps`）。
    5. **Mac 模式键鼠事件记录（M1-09）**：**通过**（`mouse_move`、`mouse_button`、`scroll` 均已实机送达 Mock Host 并按协议 v1 解码回显 `input_echo`，`Ctrl+Alt+Space` / `Ctrl+Alt+Esc` 未作为普通键发送；因 `hook.rs` 按安全设计忽略带 `LLKHF_INJECTED` 标志的软件注入按键，物理键盘敲击经 `WH_KEYBOARD_LL` 发送至 Host 待 Harvey 回到电脑前亲手按键复核，按键映射与编码逻辑已由 `cargo test` 覆盖）。 2027-01-02 修复后 Harvey 实体键盘复测：进入 Mac 模式后 Mock Host 立即收到字母 D、S，见下方记录。
    6. **`Ctrl+Alt+Space` 切换窗口/全屏 Mac 模式（M1-10）**：**通过**（实机按 `Ctrl+Alt+Space` 在窗口 `1180×760` 与全屏 Mac 模式 `1707×1067` 之间正常往返切换，日志核实 `WH_KEYBOARD_LL` 钩子安装/释放及 `mac_mode=true/false`）。 2027-01-02 Harvey 已用实体键盘复测通过，见下方记录：`Win` 未打开开始菜单，`Alt+Tab` 未打开任务切换器，Mock Host 收到了对应按键事件。
    7. **`Ctrl+Alt+Esc` 紧急释放（M1-10）**：**通过**（实机触发后立刻释放键盘钩子、退出全屏恢复窗口、提示 `Emergency release (Ctrl+Alt+Esc): keyboard hook released.` 并通知 Host `mac_mode=false`）。
    8. **文本与 PNG 剪贴板往返防循环（M1-11）**：**通过**（系统剪贴板文本 `MacLink-Phase1-Verify-Text-20270101` 与 64×64 PNG 338 B 均触发 `AddClipboardFormatListener` 发送至 Mock Host 并收到回传，SHA-256 防循环均拦截为 `clipboard from Host: dropped`，无循环刷屏）。
    9. **断线重连与超时断开（M1-12）**：**通过**（修复上述 Bug 后复测：停掉 Mock Host 立刻释放钩子并进入 `Reconnecting`，按 0/1/2/4/5 s 退避重试；时限内重启 Mock Host 于 4 s 自动恢复 `Connected`；不重启则在约 26–30 s 超时进入 `Disconnected` 并给出可读提示 `Lost connection to the Host and could not reconnect within 30 seconds.`）。
  - **2027-01-02 更新（凌晨）**：已勾选 **M1-09**，当时 **M1-10**、**M1-13** 仍待完成，现已完成，见下方记录。
  - **2027-01-02 最终验收**：以上 PRD 第 6 节 Phase 1 的 **9/9 条验收标准均为通过**；**M1-01～M1-13 全部完成，Phase 1 100% 完成**（Windows + Mock Host）。

- **键盘钩子修复与 Harvey 实体键盘复测（AuroraX，2027-01-02 00:19–00:20，北京时间）**：
  - 修复：`win-client/src-tauri/src/lib.rs` 设置 `DeviceEventFilter::Always`，取消 Tao 默认的键盘和鼠标 Raw Input 注册，解决 MacLink WebView2 窗口在前台时 `WH_KEYBOARD_LL` 收不到部分按键的问题。`hook.rs` / `hook_logic.rs` 新增 `clear_preheld_released`，在钩子持有期间清除已物理抬起、但抬起事件未被钩子收到的预按修饰键标记。新增 2 条单元测试。
  - 构建与测试：`pnpm typecheck`、`pnpm build`、`cargo check` 通过；`cargo test` **65/65 PASS**。
  - 实测：Harvey 反馈「成功了，Ctrl+Alt+space进去随便点几个字母就直接有反应了」。00:19:34 通过热键进入 Mac 模式并安装钩子，Mock Host 随即收到字母 `D`、`S` 各两次按下和抬起（共 8 条）。另外收到左 Ctrl、左 Alt 各一次按下和抬起；Space 和 Esc 未作为普通键发送。00:20:46 通过热键退出 Mac 模式，钩子已释放（`mac_mode=false`）。
  - 未覆盖：本次修复后的复测日志**没有 `Win`、`Tab` 或 `Alt+Tab` 事件**。修复前（2027-01-01 23:47 北京时间）的测试中 `Alt+Tab` 曾穿透并切到 Windows 文件资源管理器，更早一次 `Win` 曾弹出本地开始菜单。修复后这两项仅有单元测试覆盖，仍待实体键盘复核。

- **2027-01-02 Harvey 实体键盘最终复测（AuroraX，北京时间）**：
  - Harvey 确认：用 `Ctrl+Alt+Space` 进入全屏 Mac 模式；按 `Win` 未弹出 Windows 开始菜单，左下角叠加层显示按键变化；`Alt+Tab` 未打开 Windows 任务切换器；再用 `Ctrl+Alt+Space` 正常退出 Mac 模式，Windows 快捷键恢复正常。
  - Mock Host 日志确认（`eea6921`）：先记录 `mac_mode=true`，随后收到左 `Win`（`hid_usage=227`，`win_vk=91`）3 次按下和抬起（seq 1–6），以及 `Alt+Tab` 2 次（seq 7–14；左 Alt `hid_usage=226`、`win_vk=164`，Tab `hid_usage=43`、`win_vk=9`）。第一次顺序为 Alt 按下 → Tab 按下 → Tab 抬起 → Alt 抬起；第二次顺序为 Alt 按下 → Tab 按下 → Alt 抬起 → Tab 抬起。最后记录 `mac_mode=false`。日志各行没有单独时间戳，日志文件的创建时间为 13:10:25、最后写入时间为 13:13:05（北京时间）。
  - 结论：M1-10、M1-13 已勾选；PRD Phase 1 **9/9 条验收标准全部通过，Phase 1 100% 完成**。上述凌晨记录中未覆盖的 `Win` 和 `Alt+Tab` 已由本次复测补齐。

## Phase 2：macOS Swift Host

需要 Mac mini 或 MacBook（macOS 14+）。没有真机时不要把本阶段标为完成。

- [ ] **M2-01** Swift Host 骨架与配对信息
  - 模块/路径：`mac-host/`
  - 前置阅读：`docs/protocol.md` 第 2–4 节
  - 交付物：macOS 14+ Swift 程序，启动时输出 IP 和 6 位配对码
  - 验收：本机日志可见地址与配对码；配对码每次启动变化
  - 进度记录（2027-01-02，北京时间）：已完成 `mac-host/` Swift Package 骨架（`Package.swift`、`MacLinkHostCore`、`MacLinkHostCLI`、`MacLinkHostCoreTests`）并接入 GitHub Actions 免费 macOS CI（`.github/workflows/mac-host-ci.yml`，`macos-15` 运行 `swift build`、`swift test` 与 `swift run MacLinkHostCLI --print-once`）。因尚未在真实 macOS 14+ 硬件上验证，保持未勾选。

- [ ] **M2-02** 虚拟显示准备
  - 模块/路径：`mac-host/` 与运行说明
  - 前置阅读：`docs/prd.md` 第 3.6 节
  - 交付物：文档说明如何用 BetterDisplay 或 HDMI 欺骗器得到 2560×1600 16:10 主屏
  - 验收：Host 捕获的是 16:10 画面，而不是被锁在 1080p 16:9。`CGVirtualDisplay` 不作为本任务必做项
  - 进度记录（2027-01-02，北京时间）：已在 `mac-host/README.md` 写完 BetterDisplay 软件虚拟屏与 HDMI 欺骗器配置 2560×1600 16:10 主屏的准备指南。因尚未在真实 Mac 上抓取 16:10 画面验收，保持未勾选。

- [ ] **M2-03** 抓屏与硬编码
  - 模块/路径：`mac-host/`
  - 前置阅读：`docs/prd.md` 第 3.1 节、`docs/protocol.md` 第 8 节
  - 交付物：ScreenCaptureKit 60 fps + VideoToolbox H.264，实时模式，无 B 帧
  - 验收：Windows 客户端看到 Mac 桌面；支持 `request_idr`

- [ ] **M2-04** 信令、mDNS 与 WebRTC，替换 Mock Host
  - 模块/路径：`mac-host/`
  - 前置阅读：`docs/protocol.md` 全文
  - 交付物：与 Mock Host 相同的协议行为
  - 验收：Windows 客户端无需改协议即可连接真 Host；错误配对码被拒绝
  - 进度记录（2027-01-02，北京时间）：已在 `mac-host/Sources/MacLinkHostCore/` 新增 `InputCodec.swift`（`input` 二进制小端序编解码器，与 `mock-host` 向量对齐）与 `SignalingHandler.swift`（`proto = 1` 信令状态机，覆盖版本校验、`session_token` 免重输重连、配对码与 5 次锁定、`sdp_answer`/`ice_candidate`/`heartbeat`），并补齐统一三端 GitHub Actions CI（`.github/workflows/ci.yml`：`mock-host` + `win-client` + `mac-host`）。因 WebSocket 监听、mDNS 与真实 WebRTC 尚未在 macOS 真机联调，保持未勾选。

- [ ] **M2-05** CGEvent 注入与权限引导
  - 模块/路径：`mac-host/`
  - 前置阅读：`docs/protocol.md` 第 9 节
  - 交付物：把 `input` 事件注入 macOS；首次运行提示辅助功能与屏幕录制权限
  - 验收：笔记本键盘和触控板能操作 Mac；断开时释放仍按下的键

- [ ] **M2-06** Host 剪贴板与防休眠
  - 模块/路径：`mac-host/`
  - 前置阅读：`docs/prd.md` 第 3.5、7 节、`docs/protocol.md` 第 11 节
  - 交付物：`NSPasteboard.changeCount` 轮询；`IOPMAssertionCreateWithName` 防休眠
  - 验收：文本和 PNG 双向同步且无循环；Host 运行期间系统不自动休眠
  - 进度记录（2027-01-02，北京时间）：已在 `mac-host/Sources/MacLinkHostCore/ClipboardDedup.swift` 实现基于 `CryptoKit.SHA256` 的文本与 PNG 剪贴板哈希校验及防循环去重器（支持 `A -> B -> A`）。因 `NSPasteboard` 轮询与 `IOPMAssertionCreateWithName` 尚未在真机验收，保持未勾选。

## Phase 3：性能与打磨

- [ ] **M3-01** 稳定重连
  - 模块/路径：`win-client/`、`mac-host/`
  - 前置阅读：`docs/protocol.md` 第 4、12 节
  - 交付物：会话有效时重连不再输入配对码
  - 验收：短暂断网后自动恢复；Host 重启后要求重新配对

  - 进度记录（2027-01-02，北京时间）：`mock-host/` 与 `win-client/` 侧已实现并验证，`mac-host/` 尚未实现，因此保持未勾选。
    - `mock-host/`：`session_token` 只保存在进程内存中，重启即全部失效；`hello` 带有效 token 时回 `paired: true` 并直接进入 SDP；token 未知、已过期或来自上一次运行时回 `paired: false` 并记录拒绝日志（日志不含 token）。新增可选 `sessionTtlMs` 仅供测试模拟过期。
    - `win-client/`：修复自动重连会把用户先前输入的 6 位配对码再次发给 Host 的问题。现在重连只发送已保存的 `session_token`；Host 回 `paired: false`（Host 重启或 token 失效）时立即清除旧 token，不再重试，进入 `Disconnected`（同时释放键盘钩子、退出全屏），并提示「The Host no longer accepts this session (it may have restarted). Enter the current 6-digit pairing code shown on the Host to pair again.」。连接成功后不再保留配对码。
    - 验证：`mock-host` 的 `npm.cmd run build` 通过，`npm.cmd test` 16/16 通过（新增 3 条：短暂断开后用 `session_token` 恢复且不发配对码；Host 重启后旧 token 被拒绝、用当前配对码可重新配对；未知或过期 token 被拒绝）。`win-client` 的 `pnpm.cmd typecheck`、`pnpm.cmd build` 通过，`cargo check` 0 warning，`cargo test` 65/65 通过；新增 `node --test test/reconnect.test.ts` 5/5 通过。
    - 本机联调（AuroraX，信令层脚本 + 客户端判定函数）：Mock Host 保持运行时主动断开客户端，重连带 `session_token` 收到 `paired: true` 和 `sdp_offer`，未发送 `pair_request`；重启 Mock Host（同一端口、同一 `host_id`、同一测试码）后旧 token 收到 `paired: false`，客户端判定为需要重新配对并清除旧 token；随后用当前配对码重新配对成功，新 token 与旧 token 不同。未在 Tauri 窗口里做端到端点击验证。
    - 剩余：`mac-host/`（Phase 2）实现同样的 `session_token` 校验后，再勾选 M3-01。

- [ ] **M3-02** 开机自启
  - 模块/路径：`mac-host/`、`win-client/`
  - 前置阅读：`docs/prd.md` 第 5 节
  - 交付物：可开关的开机自启
  - 验收：开启后重启进入桌面会话会自动启动；关闭后不会
  - 进度记录（2027-01-02，北京时间）：`win-client/` 侧已完成可开关的 Windows 开机自启（通过 Win32 注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 的 `MacLink` 键值，提供 `get_autostart` / `set_autostart` Tauri 命令与界面勾选开关），并完成 NSIS 正式安装包构建（`win-client/src-tauri/target/release/bundle/nsis/MacLink_0.1.0_x64-setup.exe`，1,382,487 字节 / 1.32 MiB）。验证：`pnpm.cmd typecheck`、`pnpm.cmd build`、`node --test test/reconnect.test.ts`（5/5）、`cargo check`（0 warning）、`cargo test`（69/69，含 4 条新增自启单测）全部通过，且已确认本机 `HKCU\...\Run` 未残留 `MacLink` 键值。因尚未在真实重启后实测且 `mac-host/` 侧未实现，保持未勾选。

- [ ] **M3-03** 码率自适应
  - 模块/路径：`mac-host/`
  - 前置阅读：`docs/protocol.md` 第 8、10 节
  - 交付物：按链路状况调整码率
  - 验收：人为限制带宽后码率下降，画面仍可操作；恢复后码率回升

- [ ] **M3-04** 音频回传（可选，不阻塞前三项）
  - 模块/路径：`mac-host/`、`win-client/`
  - 前置阅读：`docs/prd.md` 第 4 节
  - 交付物：若决定做，先在 `docs/protocol.md` 增补音频约定
  - 验收：Mac 声音能在 Windows 播放；协议文档已先更新

- [ ] **M3-05** 延迟记录
  - 模块/路径：测试记录
  - 前置阅读：`docs/prd.md` 第 2.3 节
  - 交付物：分别记录网线直连、热点、普通局域网的实测延迟
  - 验收：记录的是实测值，并注明测试条件；不得把设计目标写成实测结果

