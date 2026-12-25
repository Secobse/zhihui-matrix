# 智绘矩阵 (Zhihui Matrix)

<p align="center">
  <strong>原生网络分流主控与 Google AI 多账号订阅额度矩阵工作台</strong><br/>
  基于 Tauri v2 + Rust + React 19 + Tailwind CSS v4 构建 · 采用 <strong>Prism Expressive v4.1</strong> 无框色阶设计系统（内置 14 套校准双生主题）
</p>

<p align="center">
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/Tauri-v2.13-24C8DB?logo=tauri&logoColor=white" alt="Tauri v2" />
  <img src="https://img.shields.io/badge/Rust-Edition_2021-000000?logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/Prism_Expressive-v4.1_(14_Themes)-F59E42" alt="Prism v4.1" />
</p>

---

## 核心定位

在日常 AI 研发与跨区协作中，开发者往往同时面临两大高频痛点：
1. **代理与内网/开发守护频发冲突**：开启全局或 TUN 代理后，公司内网域名、Tailscale 组网（`100.64.0.0/10`）、本地 UI 自动化守护或 AI 工具内嵌 WebView 频繁掉线、握手失败或每次切模式反复弹出系统管理员密码框。
2. **多 Google AI / Antigravity 付费订阅额度盲盒**：同时持有多个 Google AI Pro / Ultra 或 Starter 账号时，难以在不反复退出登录的前提下同屏掌握各账号 `Gemini (5h / 7d)` 与 `Claude / GPT (5h / 7d)` 四池剩余额度、精确重置倒计时以及月度等效 API 产出。

**智绘矩阵 (`Secobse/zhihui-matrix`)** 将这两大工程底座浓缩为一个纯粹、轻量、100% 本地隐私优先的开源桌面工作台。

---

## 双核能力总览

### 1. 代理与网络主控仪舱 (`⌘1`)

- **原生 Concord 内核与一次授权长期免密切换**：
  - 双守护协作架构（`org.secobse.zhihui-matrix.concord` + Root `zhihui-matrix-nethelper` Unix Domain Socket 提权通道），首次部署后在 **关闭 / 系统代理 / TUN 增强 / 混合接管** 之间秒级切换零弹窗。
  - 空载时自动切入 `0 MB` 休眠态，完全退出应用时自动执行 **5 项系统默认回读校验**，杜绝残留系统代理或僵死 `198.18.0.1` Fake-IP DNS。
- **单引擎互斥仲裁与外部无损共存迁移**：
  - 自动探测外部正在运行的 Clash Verge 或其他同源代理端口，严格避让不抢写路由表与系统代理；支持**一键无损导入本机既有订阅与节点缓存**（即使限时防封订阅链接已过期亦可离线继承本地缓存）。
- **AI 专属分流合成与内网 / Tailscale 零干扰**：
  - 保留机场原生策略组，自动注入 `🤖 AI` 独立锁区组、WebRTC / QUIC 防抖保护、本地回环守护直连保护、公司内网域名静态 DNS 分流以及 Tailscale `100.64.0.0/10` MagicDNS 直连豁免。
- **实时遥测与秒级网络急救**：
  - 原生 RFC 6455 WebSocket 实时连接流与上下行平滑曲线、顶部菜单栏实时网速（三源降级探针）、4 项秒级网络急救与一键自愈、分流规则热重载与快照回退。

### 2. Google AI 订阅额度矩阵 (`⌘2`)

- **最多 10 账号四池同屏监控（矩阵总览 + 卡片视图）**：
  - 同屏对比 `Google AI Ultra`、`Google AI Pro`、`Google AI Plus` 与 `Starter` 账号的 **Gemini 5h / 7d**、**Claude & GPT 5h / 7d** 四池剩余百分比、精确重置倒计时与推荐优先使用账号。
- **本机默认 `agy` 与独立隔离目录多号并行**：
  - 一键只读纳管本机默认 `agy` 登录账号（移除或解绑卡片时绝不执行 `agy logout` 影响全局 CLI）；
  - 支持基于 `~/.zhihui-matrix/agy-profiles/<id>`（并兼容自动只读发现本机既有隔离环境）的免切号 `--no-browser` + 指定 Chrome Profile 独立 OAuth 授权。
- **智能免刷节流与本机实测产出归集**：
  - 内置轻量本地 Antigravity 日志增量探针，自动归集 `5h / 7d / 当前计费周期` Token 与等效 API 美元产出，辅助识别 `Google AI Ultra` 5x 容量档位；
  - 当账号满额且本机无新增消耗时自动跳过后台 `agy` 子进程调用，零额外开销。

### 3. Prism Expressive v4.1 设计系统（14 套校准主题）

- **四级无框表面色阶（Surface 0 → Surface 3）**：全站零 `1px` 灰框与零虚线框，依靠光学色阶差、多重软阴影与同心几何圆角（`26px → 18px → 16px → 10px → 8px`）建立空间秩序。
- **14 套内置生产主题与日夜双生互切**：
  - **基准三原色 (3)**：云母浅色 (`light`)、暖曜深色 (`amber-dark`)、石墨深色 (`graphite-dark`)；
  - **主力零冲突双生 (4)**：冰川岩板 (`glacier-slate`) ↔ 深海暗潮 (`deep-tide`)、薰衣草甸 (`lavender-meadow`) ↔ 极光夜幕 (`aurora-night`)；
  - **垂直校准扩展 (7)**：白桦原纸 (`birch-paper`) ↔ 高山暮色 (`alpine-dusk`)、撒哈拉沙丘 (`sahara-dune`) ↔ 火山玄武岩 (`volcanic-basalt`)、季风青苔 (`monsoon-moss`) ↔ 午夜松林 (`midnight-pine`) / 蕨谷幽林 (`fern-hollow`)。
- **零旋转圆环加载（Zero Spinners）**：全局采用同心色阶扫光骨架屏（`.prism-shimmer`）与脉冲呼吸反馈，数值全面启用 `tabular-nums` 等宽对齐。

---

## 快速开始

### 环境要求

- **操作系统**：macOS 13+（推荐 Apple Silicon / Intel；Linux 可运行前端与非 `networksetup` 核心逻辑）
- **Node.js & 包管理器**：Node.js `>= 22`，`pnpm >= 10`
- **Rust 工具链**：Rust `>= 1.85`（Edition 2021）
- **可选 CLI**：安装 Antigravity `agy` CLI 后可开启多账号实时配额自动同步

### 本地开发与测试

```bash
# 1. 安装前端依赖
pnpm install

# 2. 运行前端单元测试与生产构建校验
pnpm test
pnpm build

# 3. 运行 Rust 后端单元测试与零警告 Clippy 检查
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings

# 4. 启动 Tauri 桌面开发工作台
pnpm tauri dev
```

### 打包桌面应用与伴生 CLI

```bash
# 构建 macOS .app / .dmg 安装包
pnpm tauri build

# 构建独立命令行诊断与守护伴生工具 zhihui-matrix-cli
cargo build --release --manifest-path src-tauri/Cargo.toml --bin zhihui-matrix-cli
```

---

## 数据存储与隐私边界

智绘矩阵遵循 **100% 本地优先（Local-First）** 与最小权限原则，无任何遥测上报或第三方云端同步依赖：

| 路径 | 权限 | 用途说明 |
| :--- | :--- | :--- |
| `~/.zhihui-matrix/proxy/` | `0700` / `0600` | 本地代理订阅清单、加密控制密钥、引擎运行态与分流规则快照 |
| `~/.zhihui-matrix/usage.db` | `0600` | 本地 SQLite（WAL 模式）：Google AI 订阅档案、活跃时间片与本机增量算力统计 |
| `~/.zhihui-matrix/agy-profiles/` | `0700` | 多账号独立隔离的 `agy` OAuth 配置目录（每个账号互不干扰） |
| `/Library/Application Support/ZhihuiMatrix/concord/` | Root `0755` | 用户显式授权部署 TUN 守护服务后安装的 Concord 内核与 `zhihui-matrix-nethelper` |

详细的双核状态机、配置合成管线与多账号同步状态机设计请参阅 [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md)。

---

## 开源协议

本项目基于 [MIT License](./LICENSE) 开源发布，由 [Secobse](https://github.com/Secobse) 组织维护。欢迎提交 Issue 与 Pull Request。
