# MacLink 协议规范（Wire & Transport）

版本：`proto = 1`（草案）  
适用：macOS Swift Host、Windows Tauri/Rust Client、本地 Mock Host。  
本文是两端消息格式的唯一事实来源。改字段先改本文，再改实现。

下文标注「约定值」的端口、超时和二进制布局，是本草案选定的默认值，原产品方案没有规定这些数字。

## 1. 传输总览

| 通道 | 协议 | 用途 |
| --- | --- | --- |
| 发现 | mDNS / DNS-SD | 找到 Host |
| 信令 | WebSocket，路径 `/maclink/v1/signal` | 握手、配对、SDP、ICE、心跳 |
| 媒体 | WebRTC Video Track | Host → Client 画面 |
| 数据 | WebRTC DataChannel | 键鼠、控制、剪贴板 |

- 默认信令端口（约定值）：`47820/tcp`。
- 局域网直连，不使用公网 STUN/TURN。ICE 只收集 host candidate。
- 加密：WebRTC 媒体与 DataChannel 使用 DTLS-SRTP。信令在 MVP 可用明文 `ws://`，但只在已配对流程中交换会话信息；配对码不得写入日志。后续若信令改为 `wss://`，不改变消息 JSON。
- 字节序：二进制消息一律 **little-endian**。
- 文本消息一律 UTF-8 JSON。

## 2. 发现

### 2.1 mDNS

- 服务类型：`_maclink._tcp.local`
- 实例名：Host 的显示名，例如 `Mac mini`
- SRV 端口：信令端口，默认 `47820`

TXT 记录（均为字符串）：

| 键 | 示例 | 含义 |
| --- | --- | --- |
| `proto` | `1` | 协议版本 |
| `name` | `Mac mini` | 显示名 |
| `id` | `host-uuid` | Host 稳定 ID |
| `fp` | `sha-256 AA:BB:...` | DTLS 证书指纹，供已配对客户端核对；首次配对以 `pair_ack` 为准 |
| `pair` | `required` | 必须配对 |

### 2.2 手动回退

mDNS 不可用（校园网隔离、跨网段）时，用户输入 `IP:port`。未写端口则使用 `47820`。点对点网线场景使用两端预先配置的固定 IP。

## 3. 信令消息信封

所有 WebSocket 文本帧：

```json
{
  "v": 1,
  "type": "hello",
  "id": "550e8400-e29b-41d4-a716-446655440000",
  "ts": 1766822400000,
  "payload": {}
}
```

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `v` | number | 协议版本，当前为 `1` |
| `type` | string | 消息类型 |
| `id` | string | 本条消息 UUID |
| `ts` | number | 发送方 Unix 毫秒时间戳 |
| `payload` | object | 见各消息 |

未知 `type`：回 `error`，`code = "unknown_type"`，不断开，除非连续异常。  
`v` 不支持：回 `error`，`code = "unsupported_version"`，然后关闭连接。

## 4. 配对与鉴权

### 4.1 规则

- 配对码为 6 位数字，Host 每次启动重新生成，并显示在 Host 本机。
- Mock Host 可使用固定测试码，但必须在启动日志中标明这是测试码。生产 Host 不得使用固定码。
- 连续 5 次错误（约定值）后锁定该连接来源 60 秒（约定值），返回 `pair_locked`。
- 配对成功后，Host 下发 `session_token`（至少 128 bit 随机值，十六进制或 base64url）和本端 DTLS 指纹。
- 客户端保存 `host_id`、`session_token`、DTLS 指纹。重连时带上 `session_token`，指纹必须一致，否则拒绝并要求重新配对。
- `session_token` 在 Host 重启后失效。

### 4.2 `hello`

连接建立后由 Client 先发，Host 再回一条 `hello`。

Client → Host：

```json
{
  "role": "client",
  "proto": 1,
  "client_id": "client-uuid",
  "client_name": "AuroraX",
  "app_version": "0.1.0",
  "session_token": null,
  "display": {
    "width": 2560,
    "height": 1600,
    "scale": 1.0,
    "refresh_hz": 60
  }
}
```

Host → Client：

```json
{
  "role": "host",
  "proto": 1,
  "host_id": "host-uuid",
  "host_name": "Mac mini",
  "app_version": "0.1.0",
  "paired": false,
  "codecs": ["H264", "HEVC"]
}
```

若 Client 的 `session_token` 仍有效，Host 在自己的 `hello` 里设 `paired: true`，双方直接进入 SDP，不再要配对码。

若 Client 带了 `session_token` 但该 token 无效（Host 已重启、token 未知或已过期），Host 仍回 `hello` 且 `paired: false`，不因此关闭连接；Client 必须丢弃已保存的 `session_token`。自动重连时 Client 只凭 `session_token` 恢复会话，不得改用记住的 6 位配对码重新配对；此时应停止重连、回到 `Disconnected`，并提示用户输入 Host 当前显示的配对码。

### 4.3 `pair_request`

Client → Host：

```json
{
  "code": "123456",
  "client_id": "client-uuid",
  "client_name": "AuroraX"
}
```

### 4.4 `pair_ack`

Host → Client，成功：

```json
{
  "ok": true,
  "session_token": "base64url-token",
  "expires_at": 0,
  "dtls_fingerprint": "sha-256 AA:BB:CC:DD",
  "host_id": "host-uuid"
}
```

`expires_at = 0` 表示直到 Host 重启或主动吊销。

失败：

```json
{
  "ok": false,
  "reason": "bad_code"
}
```

`reason` 取值：`bad_code` | `locked` | `expired` | `rejected`。

### 4.5 DTLS 指纹

WebRTC 建立后，Client 必须核对远端 SDP 中的 `a=fingerprint` 与 `pair_ack.dtls_fingerprint`（或已保存的指纹）。不一致则断开，错误码 `fingerprint_mismatch`。

## 5. SDP 与 ICE

`sdp_offer`（Host → Client，配对成功后由 Host 创建 offer）：

```json
{ "type": "offer", "sdp": "v=0..." }
```

`sdp_answer`（Client → Host）：

```json
{ "type": "answer", "sdp": "v=0..." }
```

`ice_candidate`（双向）：

```json
{
  "candidate": "candidate:1 1 UDP 2122252543 10.10.0.1 54321 typ host",
  "sdpMid": "0",
  "sdpMLineIndex": 0
}
```

候选收集结束时发送 `candidate` 为空字符串的 `ice_candidate`，表示 end-of-candidates。

## 6. 心跳

`heartbeat` 双向，信令连接存活期间每 2 秒一次（约定值）：

```json
{ "seq": 1, "reply_to": null }
```

收到后原样回一条，`reply_to` 填对方的 `seq`。连续 6 秒（约定值）没有收到任何心跳或业务消息，视为信令超时。

DataChannel `control` 上另有 `ping` / `pong`，用于界面延迟读数，见第 8 节。

## 7. `error`

```json
{
  "code": "bad_code",
  "message": "pairing code rejected",
  "fatal": false
}
```

| code | fatal | 含义 |
| --- | --- | --- |
| `unsupported_version` | true | 协议版本不支持 |
| `unknown_type` | false | 未知消息 |
| `bad_code` | false | 配对码错误 |
| `pair_locked` | false | 尝试过多，暂时锁定 |
| `unauthorized` | true | 未配对就发送了需要会话的消息 |
| `fingerprint_mismatch` | true | DTLS 指纹不一致 |
| `timeout` | true | 握手或心跳超时 |
| `busy` | true | Host 已有一个活动客户端 |
| `internal` | true | 内部错误 |

`fatal: true` 时发送方随后关闭连接。

## 8. 媒体与 DataChannel

### 8.1 视频

- 一条 Video Track，方向 Host → Client。
- 编码：必须支持 H.264；HEVC 可选。协商结果以 SDP 为准。
- 目标：2560×1600@60fps。实际分辨率由显示协商决定。
- 客户端连接成功、解码失败或明显丢包时，通过 `control` 发送 `request_idr`。

### 8.2 DataChannel

由 Host 在创建 offer 前创建三条通道：

| label | ordered | 可靠性 | 载荷 |
| --- | --- | --- | --- |
| `input` | false | `maxRetransmits: 0` | 二进制，键鼠 |
| `control` | true | reliable | JSON |
| `clipboard` | true | reliable | JSON，大内容分片 |

`input` 允许丢包和乱序。接收方用 `seq` 丢弃比已处理序号更旧的鼠标移动；按键的 down/up 不得因为乱序而永久卡住，Host 在断开时释放所有仍按下的键和鼠标键。

## 9. `input` 二进制格式

公共头，8 字节：

| 偏移 | 长度 | 字段 | 说明 |
| --- | --- | --- | --- |
| 0 | 1 | `version` | `1` |
| 1 | 1 | `type` | 见下表 |
| 2 | 2 | `flags` | 按事件定义，未用则为 0 |
| 4 | 4 | `seq` | 该通道内递增序号，`uint32` |

| type | 事件 |
| --- | --- |
| 1 | `key` |
| 2 | `mouse_move` |
| 3 | `mouse_button` |
| 4 | `scroll` |

### 9.1 键盘 `key`（type = 1）

公共头之后：

| 偏移 | 长度 | 字段 | 说明 |
| --- | --- | --- | --- |
| 8 | 1 | `action` | `0` down，`1` up，`2` repeat |
| 9 | 1 | `modifiers` | 位掩码，映射后的逻辑修饰键 |
| 10 | 2 | `hid_usage` | USB HID Keyboard/Keypad 页（0x07）的 Usage ID |
| 12 | 2 | `win_vk` | Windows 虚拟键，未知为 `0` |
| 14 | 2 | `win_scancode` | Windows 扫描码，未知为 `0` |
| 16 | 2 | `mac_keycode` | macOS `CGKeyCode`；发送方不知道时填 `0xFFFF`，由 Host 用 `hid_usage` 映射 |

`flags`：

- bit 0：扩展键（E0）
- bit 1：这是重复按下

`modifiers` 位：

| bit | 含义 |
| --- | --- |
| 0 | Control |
| 1 | Shift |
| 2 | Option / Alt |
| 3 | Command / Win |
| 4 | Caps Lock 处于开启 |

总长度 18 字节。

### 9.2 键码映射策略

规范身份是 **物理键**，不是字符。

1. Windows 钩子得到 VK、scan code、扩展位。
2. Client 转成 USB HID Usage（Keyboard page 0x07）。DOM `KeyboardEvent.code` 与该物理键一一对应，可作为调试时的可读名字，但不作为线上字段。
3. 键位映射在 **Client** 应用，然后再发送。默认：Left Win → Command，Left Alt → Option，Ctrl → Control。
4. Host 优先使用 `hid_usage` 查表得到 `CGKeyCode`。若 `mac_keycode != 0xFFFF`，且与查表结果冲突，以 `hid_usage` 为准并记日志。
5. 无法映射的键：不注入，记日志，不断开。

修饰键与常用键（节选，完整表由实现维护，并与本策略一致）：

| 物理键 | DOM code | USB HID | Windows VK | macOS CGKeyCode |
| --- | --- | --- | --- | --- |
| A | `KeyA` | 0x04 | 0x41 | 0x00 |
| Return | `Enter` | 0x28 | 0x0D | 0x24 |
| Escape | `Escape` | 0x29 | 0x1B | 0x35 |
| Space | `Space` | 0x2C | 0x20 | 0x31 |
| Left Control | `ControlLeft` | 0xE0 | 0xA2 | 0x3B |
| Left Shift | `ShiftLeft` | 0xE1 | 0xA0 | 0x38 |
| Left Alt | `AltLeft` | 0xE2 | 0xA4 | 0x3A |
| Left Win | `MetaLeft` | 0xE3 | 0x5B | 0x37（映射为 Command） |

`Ctrl+Alt+Space` 与 `Ctrl+Alt+Esc` 由 Client 本地处理，不发送给 Host。

### 9.3 鼠标移动 `mouse_move`（type = 2）

| 偏移 | 长度 | 字段 | 说明 |
| --- | --- | --- | --- |
| 8 | 1 | `mode` | `0` absolute，`1` relative |
| 9 | 1 | `reserved` | 0 |
| 10 | 2 | `buttons` | 当前按下的鼠标键位掩码 |
| 12 | 4 | `x` | absolute：`float32`，归一化 0.0–1.0；relative：`int32` 的 `dx` |
| 16 | 4 | `y` | absolute：`float32`，归一化 0.0–1.0；relative：`int32` 的 `dy` |

总长度 20 字节。

- absolute 坐标相对 Host 当前显示区域，左上为 (0, 0)，右下为 (1, 1)。
- relative 的单位是像素位移，向右、向下为正。
- `buttons`：bit 0 left，bit 1 right，bit 2 middle，bit 3 back，bit 4 forward。

### 9.4 鼠标按键 `mouse_button`（type = 3）

| 偏移 | 长度 | 字段 | 说明 |
| --- | --- | --- | --- |
| 8 | 1 | `button` | `0` left，`1` right，`2` middle，`3` back，`4` forward |
| 9 | 1 | `action` | `0` down，`1` up |
| 10 | 1 | `clicks` | 连击次数，单击为 1 |
| 11 | 1 | `reserved` | 0 |
| 12 | 4 | `x` | `float32` 归一化绝对坐标 |
| 16 | 4 | `y` | `float32` 归一化绝对坐标 |

总长度 20 字节。

### 9.5 滚轮 `scroll`（type = 4）

| 偏移 | 长度 | 字段 | 说明 |
| --- | --- | --- | --- |
| 8 | 1 | `unit` | `0` line，`1` pixel |
| 9 | 1 | `flags` | bit 0：客户端已按「自然滚动」反转 |
| 10 | 2 | `reserved` | 0 |
| 12 | 4 | `dx` | `float32` |
| 16 | 4 | `dy` | `float32`，向下为正（未反转时） |

总长度 20 字节。Host 不再二次反转已经标记反转的滚动。

## 10. `control` JSON

每条消息：

```json
{ "t": "display_caps", "seq": 1 }
```

### 10.1 显示协商

Client → Host，`display_caps`：

```json
{
  "t": "display_caps",
  "seq": 1,
  "width": 2560,
  "height": 1600,
  "scale": 1.0,
  "refresh_hz": 60,
  "codecs": ["H264", "HEVC"]
}
```

Host → Client，`display_config`：

```json
{
  "t": "display_config",
  "seq": 2,
  "width": 2560,
  "height": 1600,
  "fps": 60,
  "codec": "H264",
  "bitrate_kbps": 25000
}
```

Host 尽量匹配客户端的 16:10 分辨率。无法匹配时返回它实际输出的宽高，客户端按比例显示，不拉伸变形。

### 10.2 其他 control 消息

`request_idr`（Client → Host）：

```json
{ "t": "request_idr", "seq": 3 }
```

`ping` / `pong`（双向，用于延迟显示）：

```json
{ "t": "ping", "seq": 4, "sent_ts": 1766822400000 }
```

```json
{ "t": "pong", "seq": 5, "reply_to": 4, "sent_ts": 1766822400000 }
```

`mode`（Client → Host，告知当前是否处于 Mac 模式）：

```json
{ "t": "mode", "seq": 6, "mac_mode": true }
```

## 11. `clipboard` JSON

```json
{
  "t": "clipboard",
  "origin": "client",
  "seq": 1,
  "hash": "sha256-hex",
  "mime": "text/plain",
  "encoding": "utf8",
  "chunk_index": 0,
  "chunk_count": 1,
  "data": "hello"
}
```

| 字段 | 说明 |
| --- | --- |
| `origin` | `client` 或 `host` |
| `hash` | 完整内容的 SHA-256，十六进制 |
| `mime` | `text/plain` 或 `image/png` |
| `encoding` | 文本用 `utf8`，PNG 用 `base64` |
| `chunk_index` / `chunk_count` | 从 0 开始。单条 DataChannel 消息建议不超过 64 KiB（约定值），超出则分片 |
| `data` | 本片内容 |

去重：

- 收到的 `hash` 若等于本地剪贴板当前哈希，丢弃。
- 因远端同步而写入本地剪贴板时，记录该哈希，下一次本地监听发现相同哈希则不再回传。

## 12. 连接状态机

```text
Idle -> Discovering -> Pairing -> Signaling -> Connected -> Reconnecting -> Disconnected
```

| 状态 | 进入条件 | 离开 |
| --- | --- | --- |
| `Idle` | 客户端启动，尚未开始连接 | 用户连接或自动连接 → `Discovering` |
| `Discovering` | 开始 mDNS，或用户已给出手动 IP | 找到地址 → `Pairing`；发现超时且没有手动 IP → `Disconnected` |
| `Pairing` | WebSocket 已连接，完成 `hello` | 已有有效 `session_token` 或 `pair_ack.ok = true` → `Signaling`；失败且用户取消 → `Disconnected` |
| `Signaling` | 交换 SDP / ICE | ICE 与 DTLS 成功且指纹匹配 → `Connected` |
| `Connected` | 视频或 DataChannel 可用 | 连接丢失 → `Reconnecting`；用户主动断开 → `Disconnected` |
| `Reconnecting` | 非主动断开 | 恢复 → `Connected`（会话有效则跳过输入配对码）；超过重连时限 → `Disconnected` |
| `Disconnected` | 失败、超时或主动断开 | 用户再次连接 → `Discovering` |

超时与重连（约定值）：

| 项目 | 值 |
| --- | --- |
| mDNS 发现等待 | 3 秒，之后提示手动输入 IP |
| WebSocket 连接 | 5 秒 |
| 配对等待用户输入 | 不自动超时；错误次数触发锁定 |
| SDP / ICE 完成 | 10 秒 |
| 心跳间隔 / 判定丢失 | 2 秒 / 6 秒 |
| 重连 | 立即试一次，然后 1、2、4、5 秒退避，最长间隔 5 秒，总时限 30 秒 |

重连期间 Client 必须释放键盘钩子对「已断开」状态的占用：若仍处于 Mac 模式，保持全屏并显示重连中，但 `Ctrl+Alt+Esc` 仍可退出。进入 `Disconnected` 后释放钩子并退出全屏。

同一 Host 同时只接受一个 Client。第二个连接收到 `busy`。

## 13. Mock Host 契约

Mock Host 用于没有 Mac mini 时在 Windows 上开发客户端。它必须遵守本协议，而不是另做一套消息。

必须提供：

1. 在 `0.0.0.0:47820` 监听 WebSocket `/maclink/v1/signal`。
2. 启动时打印监听地址和 6 位配对码。测试码可以固定，但要标明是测试码。
3. 尽量发布 mDNS `_maclink._tcp.local`；发布失败不视为致命，手动 IP 仍须可用。
4. 实现 `hello`、`pair_request`、`pair_ack`、`sdp_offer`、`sdp_answer`、`ice_candidate`、`heartbeat`、`error`。
5. 视频：发送 2560×1600 测试图案，目标 60 fps。图案上应有可见的帧计数或时间戳，便于确认画面在更新。可用 WebRTC 测试源或 canvas 帧编码，编码为 H.264。
6. `input`：解析二进制键鼠事件，打印到日志，并可通过 `control` 回一条 `input_echo`，便于客户端显示最近事件：

```json
{
  "t": "input_echo",
  "seq": 10,
  "event": "key",
  "detail": { "action": "down", "hid_usage": 4 }
}
```

7. `clipboard`：收到客户端剪贴板后原样回传，`origin` 改为 `host`，哈希不变。相同哈希不重复回传。
8. `control`：响应 `display_caps`，返回 `display_config`（2560×1600、60 fps、H.264）；响应 `ping`；收到 `request_idr` 时记录日志。
9. 支持主动断开，便于客户端测试 `Reconnecting`。

Mock Host 不需要：真实屏幕采集、CGEvent 注入、虚拟显示器、macOS 权限。
