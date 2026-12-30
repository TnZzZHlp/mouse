# ATK X1 NearLink 8K 电量协议（EVISION）

日期：2026-12-30，基于 ATK 官方网页驱动静态逆向分析整理。
设备底部铭牌为 **ATK 烈空 X1 系列轻量化鼠标 / ATK Blazing Sky X1**，型号 **ATK X1 NearLink 8K**（500mAh）。

与使用 Compx Report 8 协议的 **ATK X1 PRO**（`373B:1016` / `101A` / `101B`）不同，
ATK X1 NearLink 8K 在官方驱动中归属 **EVISION** 芯片方案（控制器类 `Lr`，传输基类 `HZ` / `eu`），
不使用 Compx 校验和，也不使用 `GetMouseCIDMID` 配对型号校验。

## 设备标识与 HID 集合

| 连接方式 | VID:PID（十六进制） | VID:PID（十进制） | Windows 原生电量集合 | Report ID |
|---|---|---|---|---|
| 有线 USB（8K） | `373B:108B` | `14139:4235` | `FFB0:0001`（`MI_01/COL04`） | `04`（4） |
| 8K 星闪接收器 | `373B:108C` | `14139:4236` | `FFB3:0001`（`MI_01/COL05`） | `05`（5） |

> 注：WebHID 设备选择器过滤 `FFB2:0001`（`MI_01/COL03`）以打开整组 `MI_01` 接口，但在 Windows 实机 `HIDP_CAPS` 枚举中：
> - `COL02` (`FFB1:0001`)：Out=13，Report ID 8（不使用）
> - `COL03` (`FFB2:0001`)：In=64 / Out=64，Report ID 9（配对通道；向此集合发 Report 5 会返回 `ERROR_INVALID_FUNCTION (os error 1)`）
> - `COL04` (`FFB0:0001`)：In=64 / Out=64，Report ID 4（有线通道）
> - `COL05` (`FFB3:0001`)：In=64 / Out=64，Report ID 5（无线星闪接收器通道）
> - `COL06` (`FFB4:0001`)：In=64 / Out=64，Report ID 6（不使用）

`373B:108C` 在官方清单中专用于 `ATK X1 Nearlink`（同方案的 `ATK F1 Nearlink` 使用独立的接收器 PID `4473` / `0x1179`）。
官方清单中未验证的其他 EVISION 型号（如 F1 NearLink、A9 Ultimate NearLink）不纳入匹配范围。

## GET 请求与响应格式

WebHID payload 长度 `BUFFER_LEN = 63`（不含 Report ID），数据区起始偏移 `DATA_OFFSET = 7`。
Windows 原生 HIDAPI 报告包含前导 1 字节 Report ID，因此输入与输出均为 **64 字节**。

### `power_info` 请求（只读）

命令 ID `ju.power_info = 26`（`0x1A`），每次查询递增 16-bit 小端 `request_code`（`1..=65535`，跳过 `0`）。

| 原生偏移 | 含义 | 值 |
|---|---|---|
| `[0]` | HID Report ID | 有线 `04`，无线接收器 `05` |
| `[1..3]` | 16-bit 小端 `request_code` | 例如首次查询为 `01 00` |
| `[3]` | 命令 ID（`power_info`） | `1A`（`26`） |
| `[4..64]` | 其余保留字节 | 全 `00` |

示例（无线接收器，`request_code = 1`）：

```text
05 01 00 1A 00 00 00 00 ... (共 64 字节，后续全 00)
```

### `power_info` 响应

官方驱动通过 `HZ.handleInputReport` 按小端 `u16` 匹配 `[1..3]` 的 `request_code`，
再用 `YH()` 检查整个 63 字节 payload 是否全 `0`（全 `0` 判定为“设备未连接”），
最后从 payload 偏移 `DATA_OFFSET = 7`（即原生偏移 `[8]`）切片交给 `C1.createBattery(data)` 解析。

| 原生偏移 | WebHID payload 偏移 | 含义 | 说明 |
|---|---|---|---|
| `[0]` | - | HID Report ID | 应与请求一致（`04` 或 `05`） |
| `[1..3]` | `[0..2]` | `request_code`（LE u16） | 与当前在途请求匹配；分配与匹配均跳过已知异步事件头（DPI `0x0401`、配对 `0xFF0C`、休眠 `0xFE0C`/`0x000C`）并过滤 `unOnLine` |
| `[3]` | `[2]` | 命令/状态字节 | 已知 ATK HUB 本地重试耗尽时构造占位 `FF`，防御性拒绝 `FF`；真实硬件响应值待 Windows 抓包确认 |
| `[8]` | `[7]`（`data[0]`） | 电量百分比 | `0..=100`；超出 `100` 拒绝（不盲目截断为 100） |
| `[9]` | `[8]`（`data[1]`） | 充电状态码 | `0` 未充电，`1` 正在充电；其他值保留为 `Charging::Unknown(v)` |

## 官方来源与复现

静态读取 [ATK 官方网页驱动](https://hub.atk.pro/)（production **v3.2.38**）的前端模块：

- `https://bpcdn.atkgear.com/hub-v3/production/3.2.38/static/useDevice-BxUJL1w1.js`
  - SHA-256: `a33544a35550a7c99255e9c80252acabf1bb2b6763e09e24b1e79f05fa85a6fe`
  - 包含设备清单 `Qme`（`solutionProvider: EVISION`、`4235`/`4236`、`usagePage: 65458`、`usage: 1`）、命令枚举 `ju.power_info = 26`、帧基类 `li`（`BUFFER_LEN=63, DATA_OFFSET=7`）、传输类 `HZ` 及控制器 `Lr`（有线 `reportId=4`、无线 `reportId=5`、`getPowerInfo()`）。
- `https://bpcdn.atkgear.com/hub-v3/production/3.2.38/static/profile-utils-CGQMA98a.js`
  - SHA-256: `1e37a1c334ee1c7a1cf15571099ad1cc74ae054806b12cb1a88bf3b1c8778d9f`
  - 包含请求包基类 `Po`（`Jv`），写入 `commandId` 到 payload `[2]`。
- `https://bpcdn.atkgear.com/hub-v3/production/3.2.38/static/SensorOffsetStage-DX8ZkGLT.js`
  - SHA-256: `e5d814498b4e110746e2cca4b9c0c786563d37782e501ad94175fc88894b7ba1`
  - 包含 `Ot.createBattery`（`C1.createBattery`），从 `data[0]` 读取电量、`data[1]` 读取充电状态。
- `https://bpcdn.atkgear.com/hub-v3/production/3.2.38/static/utils-4G-ca4LR.js`
  - SHA-256: `ed5f9b533fbce873706a1b1d91131fc213916588fc4150bc686b8a79707e817f`
  - 包含 `YH()` 全零 payload 离线检查。
- `https://bpcdn.atkgear.com/hub-v3/production/3.2.38/static/base-hid-device-CjMpPaD7.js`
  - SHA-256: `c5b2afe8db2521c9c705ccce34ea0cc740fec8be9a9ddf610cd87797e4d10bdd`
  - 包含 `acquireRequestCode()`、`promiseRun()` 与 `sendReport(reportId, data)`。

## Windows 真机核验命令

```powershell
# 查看 HID 集合元数据与重建描述符
cargo run --locked --example inspect_hid -- 373b 108c
cargo run --locked --example inspect_hid -- 373b 108b

# 发送只读 EVISION power_info 查询并打印原始 64 字节响应
cargo run --locked --example query_atk_nearlink -- 108c
cargo run --locked --example query_atk_nearlink -- 108b

# 使用正式传输后端探测一次
cargo run --locked -- --probe --device atk-x1-nearlink-8k
```

## 验证状态

| 项目 | 当前证据 |
|---|---|
| VID/PID/Usage (`373B:108B`/`108C`, `FFB2:0001`) | ATK HUB v3.2.38 设备清单静态分析 |
| Report ID（有线 `4` / 无线 `5`） | ATK HUB v3.2.38 控制器 `Lr` 静态分析 |
| 请求命令 `0x1A` 与 63 字节 payload | ATK HUB v3.2.38 `ju`/`li`/`Po` 静态分析 |
| 电量与充电字段偏移（`DATA_OFFSET = 7`，原生 `[8]`/`[9]`） | ATK HUB v3.2.38 `C1.createBattery` 静态分析 |
| 异步事件头（DPI / 休眠 / 配对 / `unOnLine`） | ATK HUB v3.2.38 `HZ.handleInputReport` 静态分析 |
| Windows 原生 HID 集合与 64 字节报告长度（`373B:108C`） | Windows 真机 `HIDP_CAPS` 已实测确认（`COL04=FFB0/ID4`, `COL05=FFB3/ID5`, In=64/Out=64） |
| `[3]` 响应头语义、无线休眠/关机响应与充满状态码 | 待 Windows 真机抓包核验 |

## 实现边界

- 协议校验位于 `src/devices/protocols/evision.rs`，设备驱动位于 `src/devices/atk/x1_nearlink_8k.rs`。
- 独立只读传输后端位于 `src/transport/evision.rs`，仅发送固定 `power_info`（`0x1A`）查询，连接后立即查询，随后每 15 秒查询，3 秒超时交由监控层重试并保留上次有效读数与时间。
- 待 Windows 实机抓包后可在此文档补充真实 64 字节响应样本及休眠/充电切换记录。
