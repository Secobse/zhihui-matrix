# 智绘矩阵 (Zhihui Matrix) 系统架构设计

本文档阐述 `智绘矩阵` 的双核工程架构：**原生 Concord 代理与内网共存引擎**、**Google AI 多账号订阅额度同步引擎**，以及 **Prism Expressive v4.1** 前端设计令牌体系。

---

## 1. 总体分层架构

```mermaid
flowchart TB
  subgraph UI["React 19 + Tailwind v4 · Prism Expressive v4.1 (14 Themes)"]
    Shell["AppShell (AppSidebar + CommandPalette ⌘K + PrismThemePopover)"]
    ProxyUI["代理与网络工作区 (⌘1)\n主控仪舱 · 策略组矩阵 · 订阅管理 · 分流微调 · 网络急救"]
    QuotaUI["Google AI 订阅额度工作区 (⌘2)\n4 列指标带 · 智能同步栏 · 4 列高密度矩阵表 / 卡片视图 · 免切号授权"]
    Shell --> ProxyUI
    Shell --> QuotaUI
  end

  subgraph Core["Tauri v2 Rust 核心层 (单文件严格 <= 500 行)"]
    Arbiter["proxy_engine::arbiter\n5 态单引擎互斥仲裁器"]
    Synth["proxy_engine::synthesizer + overlay\nAI 独立锁区 · 内网静态 DNS · Tailscale 豁免合成"]
    Lifecycle["proxy_engine::lifecycle + restore\n免密热切换 · 0 MB 休眠 · 5 项系统默认回读校验"]
    WS["concord_ws + menubar_speed\nRFC 6455 实时连接流 · 三源菜单栏网速探针"]
    AgySync["ai_subscriptions\n默认 agy 只读纳管 · 隔离目录并行 · 30m 免刷节流"]
    Probe["google_usage_probe + model_pricing\nAntigravity 日志增量扫描 · 5x Ultra 容量推断"]
  end

  subgraph OS["macOS 系统与本地持久化边界"]
    NetHelper["org.secobse.zhihui-matrix.nethelper\n/var/run/zhihui-matrix-nethelper.sock (HMAC 鉴权)"]
    Concord["org.secobse.zhihui-matrix.concord\n127.0.0.1:17990 (Mixed) · 127.0.0.1:19190 (Controller)"]
    SQLite["~/.zhihui-matrix/usage.db (SQLite WAL)"]
    Profiles["~/.zhihui-matrix/agy-profiles/<id> (0700)"]
  end

  ProxyUI <-->|Tauri IPC & Events| Arbiter
  ProxyUI <-->|Tauri IPC| Synth
  ProxyUI <-->|Tauri IPC| Lifecycle
  ProxyUI <-->|Events| WS
  QuotaUI <-->|Tauri IPC & Events| AgySync
  Lifecycle <-->|UDS / Loopback| NetHelper
  NetHelper --> Concord
  AgySync <--> SQLite
  AgySync <--> Profiles
  Probe --> SQLite
```

---

## 2. 原生代理与内网共存引擎 (`src-tauri/src/proxy_engine/`)

### 2.1 独立命名空间与端口规划

为确保与开发者本机已安装的外部代理工具零冲突共存，智绘矩阵采用完全独立的端口与守护进程命名空间：

- **默认混合代理端口**：`127.0.0.1:17990`
- **默认本地控制端口**：`127.0.0.1:19190`（强制 `32-byte` 随机十六进制 Bearer Secret，仅监听 `127.0.0.1` 回环地址并经过 SSRF 防护校验）
- **Root 提权协助通道**：Unix Domain Socket `/var/run/zhihui-matrix-nethelper.sock`（回退口 `127.0.0.1:19191`），每次指令均验证本地 `controller.secret`
- **LaunchDaemon 标识**：
  - `org.secobse.zhihui-matrix.concord`
  - `org.secobse.zhihui-matrix.nethelper`

### 2.2 五态单引擎互斥仲裁 (`ArbiterPhase`)

`arbiter.rs` 纯函数状态机在每次读取快照或切换接入模式前评估五种确定性状态：

1. `system_default`：系统直连，无任何代理接管；
2. `native_active`：智绘矩阵原生 Concord 正常接管（`sysproxy` / `tun` / `hybrid`）；
3. `verge_active`：检测到外部 Clash Verge 或同源代理控制口/系统代理在线，智绘矩阵自动进入只读避让态，绝不争抢路由表或篡改外部配置；
4. `conflict`：双方同时活跃，界面醒目提示并提供一键平滑移交；
5. `dirty`：本地状态记录为活跃但控制口失联，触发一键自愈清理。

### 2.3 FlClash 风格无损配置合成管线 (`synthesizer.rs` + `overlay.rs`)

智绘矩阵绝不信任远端订阅自带的 `dns`、`tun` 或监听端口字段，而是仅提取并清洗订阅中的节点与策略组，由本地合成器统一接管网络栈：

1. **策略组增强**：保留订阅原生分组，自动将纯节点组按容灾优先级优化，并在主组后注入 `🤖 AI` 专属策略组（按地区与节点质量排序，过滤高倍率或低配节点）。
2. **高优先级防护规则链**：
   - 本地回环与开发守护进程直连豁免；
   - WebRTC STUN 端口与 AI 域名 UDP/443 QUIC 抑制（强制回退稳定 TCP/TLS + HTTP/2，消除浏览器及内嵌 WebView 偶发 `EOF` 断流）；
   - 用户自定义高优分流规则（支持选择性断开受影响旧连接并保留最多 10 份一键撤销快照）；
   - 公司内网域名后缀（配合静态 DHCP 内网 DNS `nameserver-policy` + `fake-ip-filter`）与 Tailscale `100.64.0.0/10` / `*.ts.net` 直连保护；
   - AI 平台域名集合自动路由至 `🤖 AI` 组。

---

## 3. Google AI 多账号订阅额度引擎 (`src-tauri/src/ai_subscriptions/`)

### 3.1 双模式 `agy` 凭证安全边界

| 模式 | 标识 (`agy_profile_mode`) | 凭证路径 | 解绑或删除卡片行为 |
| :--- | :--- | :--- | :--- |
| **本机默认环境** | `default` | 用户全局默认 `agy` 登录态 | **严格只读**：仅写入本地忽略列表，绝不调用 `agy logout` |
| **内部新建隔离环境** | `isolated` (`zhm_*`) | `~/.zhihui-matrix/agy-profiles/zhm_*` | 调用隔离 `agy logout` 并清理该隔离目录 |
| **外部发现隔离环境** | `isolated` (非 `zhm_*`) | `~/.zhihui-matrix/agy-profiles/<name>` 或兼容目录 | **严格只读保护**：仅从矩阵移除记录，绝不登出或删除磁盘目录 |

### 3.2 四池配额解析与 `Google AI Ultra` 容量识别

- **多信封容错解析 (`agy_parser.rs`)**：兼容 `agy --no-server usage --json`、`agy -p "/usage" --output-format json` 与纯文本回退解析，自动拆解 `Gemini (5h / 7d)` 与 `Claude / GPT (5h / 7d)` 四个独立配额桶，过滤 `1970-01-01T00:00:00Z` 占位时间并提取瓶颈池。
- **套餐档位自动校准 (`agy_isolated_scan.rs`)**：
  1. 单周池无二级池自动识别为 `Antigravity Starter Quota`；
  2. 结合 `/credits` 输出中的 `remaining_credits` 与升级链接特征识别 `Google AI Ultra`；
  3. 对本机活跃账号结合 `google_usage_probe.rs` 采集的窗口内等效 API 美元消耗与消耗比例（5x Pro 容量阈值）精准晋升 `Google AI Ultra`。
- **智能免刷节流 (`refresh.rs`)**：定时巡检时，若账号上次同步处于 100% 满额且本机 `usage_events` 无新增本地请求，则直接命中免刷快路径，0 子进程开销。

---

## 4. Prism Expressive v4.1 视觉治理规范

前端样式层（`src/styles/prism-*.css` 与 `src/theme.ts`）严格执行以下五项工程约束：

1. **14 套校准双生主题**：6 套浅色与 8 套深色主题在 `html[data-theme="<slug>"]` 上完整定义四级色阶与语义容器色，支持一键日夜双生翻转与跟随系统自动切换配对双生。
2. **高明度主色深色前景反转**：所有实心主色按钮、激活分段胶囊、滑动指示器与开启态液态开关滑块一律使用 `var(--prism-on-primary)`，严禁硬编码 `#ffffff`。
3. **无框四级色阶表面**：全站组件不依赖 `1px solid` 灰色描边或虚线框，仅在高对比度无障碍模式（`@media (forced-colors: active)`）下回退系统轮廓线。
4. **零旋转圆环 Spinner**：异步加载统一采用 `.prism-shimmer` 同心色阶扫光骨架屏或 `.prism-busy-pulse` 呼吸脉冲。
5. **代码模块化红线**：全仓库所有 `.rs`、`.ts`、`.tsx`、`.css` 源文件严格受 CI 门禁约束，单文件不超过 `500` 行。
