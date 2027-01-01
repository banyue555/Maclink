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

- [ ] **M1-05** Tauri 2 客户端壳与连接界面
  - 模块/路径：`win-client/`
  - 前置阅读：`docs/prd.md`、`docs/protocol.md` 第 2–4 节
  - 交付物：Tauri 2 窗口；可输入 `IP:port` 和 6 位配对码；显示连接状态
  - 验收：Windows 上能启动；能连到本机 Mock Host；状态文字对应用户可理解的状态机名称

- [ ] **M1-06** 客户端发现
  - 模块/路径：`win-client/`
  - 前置阅读：`docs/protocol.md` 第 2 节
  - 交付物：浏览 `_maclink._tcp.local`，并保留手动 IP 入口
  - 验收：mDNS 可用时列出 Mock Host；mDNS 不可用时手动 `IP:port` 仍能连接

- [ ] **M1-07** 客户端配对、信令与画面
  - 模块/路径：`win-client/`
  - 前置阅读：`docs/protocol.md` 第 4–8、12 节
  - 交付物：`hello`、配对、SDP/ICE、指纹核对、全屏或窗口内播放测试画面
  - 验收：正确配对后看到 Mock Host 测试画面；错误配对码不能进入画面；指纹不一致时断开并提示

- [ ] **M1-08** FPS 与延迟叠加
  - 模块/路径：`win-client/`
  - 前置阅读：`docs/prd.md` 第 3.1 节、`docs/protocol.md` 第 10.2 节
  - 交付物：画面角落显示 FPS 和基于 `ping`/`pong` 的延迟 ms
  - 验收：连接 Mock Host 后两个数字持续更新

- [ ] **M1-09** 键鼠捕获与编码
  - 模块/路径：`win-client/src-tauri/`
  - 前置阅读：`docs/protocol.md` 第 9 节
  - 交付物：Mac 模式下采集键盘和鼠标，按协议二进制经 `input` 发送；默认 Win→Command、Alt→Option
  - 验收：Mock Host 日志或 `input_echo` 能看到对应事件；`Ctrl+Alt+Space` 和 `Ctrl+Alt+Esc` 不作为普通按键发给 Host

- [ ] **M1-10** 低级键盘钩子与热键
  - 模块/路径：`win-client/src-tauri/`
  - 前置阅读：`docs/prd.md` 第 3.2–3.3 节
  - 交付物：`WH_KEYBOARD_LL`；`Ctrl+Alt+Space` 切换 Mac 模式；`Ctrl+Alt+Esc` 紧急释放
  - 验收：Mac 模式下 `Alt+Tab`、`Win` 不触发 Windows；`Ctrl+Alt+Space` 能退出并回到之前的 Windows 焦点；`Ctrl+Alt+Esc` 释放钩子并退出全屏后，Windows 快捷键恢复。钩子回调中无阻塞操作

- [ ] **M1-11** 客户端剪贴板
  - 模块/路径：`win-client/`
  - 前置阅读：`docs/protocol.md` 第 11 节
  - 交付物：`AddClipboardFormatListener`；文本与 PNG 经 `clipboard` 发送并接收回传
  - 验收：复制文本后 Mock Host 回传一致；PNG 往返一致；不会因回传再次发送形成循环

- [ ] **M1-12** 状态机与重连
  - 模块/路径：`win-client/`、`mock-host/`
  - 前置阅读：`docs/protocol.md` 第 12 节
  - 交付物：实现 `Idle -> Discovering -> Pairing -> Signaling -> Connected -> Reconnecting -> Disconnected`
  - 验收：断开 Mock Host 后进入 `Reconnecting`；在时限内恢复 Mock Host 后回到 `Connected`；超时进入 `Disconnected`，钩子被释放，界面有错误说明

- [ ] **M1-13** Phase 1 联调记录
  - 模块/路径：`docs/tasks.md`
  - 前置阅读：`docs/prd.md` 第 6 节 Phase 1
  - 交付物：逐条对照 PRD Phase 1 验收标准的结果记录
  - 验收：9 条标准均有通过或失败说明；失败项不得标为完成

### 当前已核实进度记录（2027-01-01，北京时间）

- **Phase 0（M0-01～M0-02）**：已完成并核实。
- **Mock Host（M1-01～M1-04）**：已合并至 `main`，在 `mock-host/` 下实测 `npm.cmd install`、`npm.cmd run build`、`npm.cmd test`（**13/13 PASS**，含 Chromium 实测解码 2560×1600 动态 H.264 测试画面、三条 DataChannel、键鼠回显、文本/PNG 剪贴板往返防循环、mDNS 及降级手动连接）。
- **Windows Tauri 2 Client（M1-05～M1-12）**：代码已合并至 `main`，在 `win-client/` 下实测 `pnpm install`、`pnpm typecheck`、`pnpm build`、`cargo check`（0 warning / 0 error）、`cargo test`（**63/63 PASS**）。因尚未在桌面端进行人工交互联调（Tauri 窗口实机连接 Mock Host、`WH_KEYBOARD_LL` 实体按键接管与 `Ctrl+Alt+Space` / `Ctrl+Alt+Esc` 实测、系统剪贴板联调与断线重连），M1-05～M1-13 暂保持 `[ ]`，待桌面联调逐条验收后勾选。
## Phase 2：macOS Swift Host

需要 Mac mini 或 MacBook（macOS 14+）。没有真机时不要把本阶段标为完成。

- [ ] **M2-01** Swift Host 骨架与配对信息
  - 模块/路径：`mac-host/`
  - 前置阅读：`docs/protocol.md` 第 2–4 节
  - 交付物：macOS 14+ Swift 程序，启动时输出 IP 和 6 位配对码
  - 验收：本机日志可见地址与配对码；配对码每次启动变化

- [ ] **M2-02** 虚拟显示准备
  - 模块/路径：`mac-host/` 与运行说明
  - 前置阅读：`docs/prd.md` 第 3.6 节
  - 交付物：文档说明如何用 BetterDisplay 或 HDMI 欺骗器得到 2560×1600 16:10 主屏
  - 验收：Host 捕获的是 16:10 画面，而不是被锁在 1080p 16:9。`CGVirtualDisplay` 不作为本任务必做项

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

## Phase 3：性能与打磨

- [ ] **M3-01** 稳定重连
  - 模块/路径：`win-client/`、`mac-host/`
  - 前置阅读：`docs/protocol.md` 第 4、12 节
  - 交付物：会话有效时重连不再输入配对码
  - 验收：短暂断网后自动恢复；Host 重启后要求重新配对

- [ ] **M3-02** 开机自启
  - 模块/路径：`mac-host/`、`win-client/`
  - 前置阅读：`docs/prd.md` 第 5 节
  - 交付物：可开关的开机自启
  - 验收：开启后重启进入桌面会话会自动启动；关闭后不会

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
