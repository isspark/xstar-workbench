# XStar Desktop 技术方案设计

版本：0.1 草案 · 2026-12-18 · 对应 [PRD 0.1](./PRD.md) · 状态：待原型验证

## 1. 架构决策

采用 Tauri 2 + Rust + Vue 3/TypeScript。Rust 宿主管理系统资源和权限，Vue 负责控制中心及桌面展示，官方插件通过清单注册组件、页面、命令和适配器。所有业务入口都随插件启停注册和注销。Tauri 原生插件在构建时集成，XStar 用户插件由宿主运行时管理。

| 决策 | 原因与代价 |
| --- | --- |
| 单个 Rust 宿主，按职责分模块 | 共享采样、配置和窗口生命周期；同进程错误仍可能影响整个宿主，需安全启动 |
| 官方 `.xsp` 采用声明式贡献，宿主内置受审查的组件和操作实现 | 可离线安装、立即启停；新增任意代码能力要随宿主发布。此阶段无法运行第三方 JS、DLL 或 WASM |
| 每个可见桌面组件一个紧凑的无边框窗口 | 便于拖动、缩放适配和输入命中；先测量两个 WebView 的开销，再决定是否合并渲染 |
| 外部控制台承载交互 CLI | 用户退出宿主后会话继续；不读取终端输出，不推断执行状态 |
| SQLite 单写队列、按用户保存 | 事务覆盖配置和插件登记；文件系统与数据库间依靠启动对账恢复 |

## 2. 工程边界

pnpm Workspace 管理前端，Cargo Workspace 管理 Rust。首版只建立实际使用的模块，`platform` 的公开接口不暴露 HWND 等平台类型。

| 位置 | 职责 | 对应需求 |
| --- | --- | --- |
| `apps/desktop/src` | Vue、Vite、Pinia、控制中心、桌面组件注册表、权限确认界面 | HOST-01、LAY-01 |
| `apps/desktop/src-tauri` | 入口、单实例、托盘、自动启动、Tauri capabilities、IPC 路由、退出协调 | HOST-01、SAFE-01 |
| `crates/core/src/plugins` | 官方目录、校验、依赖、授权、生命周期、资源回收 | PLG-01、PLG-02 |
| `crates/core/src/services` | 布局、消息分发、采样调度、应用目录、项目与启动记录 | LAY-01、MON-01、DOCK-01、AI-01、AI-02 |
| `crates/core/src/storage` | 数据库迁移、事务、备份、日志脱敏 | SAFE-01、PLG-02 |
| `crates/platform` | Windows 实现：windows-rs、sysinfo、显示器与控制台；提供模拟实现用于测试 | LAY-01、MON-01、DOCK-01、AI-02 |
| `packages/contracts`、`plugins/*` | 版本化清单 Schema、IPC 类型、官方插件清单、资源及构建脚本 | PLG-01、AI-01 |

依赖方向：Tauri 入口组合核心服务与平台实现；服务依赖平台接口。WebView 只调用获准的业务命令。Tokio 负责异步任务，阻塞采样、磁盘校验与数据库操作移出 UI 线程，窗口操作回投主线程。

## 3. 插件协议与权限（PLG-01、PLG-02、SAFE-01）

### 3.1 清单 v1

`.xsp` 为 ZIP，根目录为 UTF-8 `manifest.json`，资源限 PNG 和本地化 JSON。示例为设计契约：

```json
{
  "schemaVersion": 1,
  "id": "xstar.monitor",
  "name": "系统资源监控",
  "version": "0.1.0",
  "host": ">=0.1.0 <0.2.0",
  "platforms": ["windows-x64"],
  "requires": {},
  "permissions": ["metrics.cpu", "metrics.memory", "layout.own"],
  "contributes": [
    {"kind": "widget", "id": "overview", "renderer": "monitor.v1"}
  ]
}
```

清单 ID 使用小写 ASCII 分段，版本按 SemVer；贡献项唯一键为 `(pluginId, id)`。Schema 禁止未知字段。Rust 注册表按插件 ID 限制可用的贡献类型、实现和权限，清单无权指定系统命令、远程入口或原生库。

| 插件 ID | 贡献 | 许可范围 |
| --- | --- | --- |
| `xstar.monitor` | `widget:monitor.v1` | CPU、内存、GPU、磁盘、网络与可选温度，最近 2 分钟历史曲线，自己的布局 |
| `xstar.dock` | `dock:launcher.v1` | 管理自己的布局和已固定条目，仅启动用户选定的应用 |
| `xstar.ai` | `panel:projects.v1`、托盘最近项 | 选择项目、管理最近记录、请求启动已启用适配器 |
| `xstar.opencode`、`xstar.codex` | `ai-provider`，分别绑定固定工具类型 | 各自获准的程序路径及已确认的项目组合；均依赖 `xstar.ai` |

### 3.2 安装与恢复

1. 构建时生成包含每份官方包 ID、版本和 SHA-256 的目录并编入宿主，发行时验证宿主安装包签名。离线目录与本地文件走同一入口。摘要以可信宿主为根，拒绝仅在包内自报的摘要。
2. 将包复制至用户数据目录内随机暂存区，限制压缩包 10 MiB、展开总量 32 MiB、条目 256 个；先匹配摘要，再解析同一份数据。拒绝绝对路径、路径回退、链接、重复文件名及大小写冲突。解压时再次累计实际字节。禁止安装脚本。
3. 校验清单、平台、版本、权限和依赖图，拒绝循环、重复版本、冲突。批量安装展示全部变更；取消即清理暂存。确认后按依赖顺序处理。
4. 在同卷按摘要原子重命名包文件至 `packages/`，SQLite 事务登记整批安装和授权；未提交的文件不激活。资源从校验后的包读取。安装默认停用，可在确认页勾选安装后启用。
5. 启动时核对登记和包摘要。清理无引用暂存与孤立文件，缺失或变更的包标记 `blocked`，保留设置并提供修复入口。已升级宿主不再认可的包也应阻止加载。

### 3.3 运行与回收

持久化用户期望 `enabled`，运行态分 `disabled / activating / active / stopping / failed / blocked`。同一插件的写操作串行；依赖先启用，注销顺序相反。停用仍被启用插件依赖的组件时列出影响项，经确认一并停用；卸载前须先移除已安装的依赖方。

激活阶段创建独立资源集合，记录窗口、订阅、菜单、取消令牌和本次激活代号。全部成功后发布 `active`。失败时逆序释放，记录错误并允许手动重试。停用先拒绝新请求、递增代号使旧回调失效，再取消采样、销毁窗口和注销菜单。已启动的用户应用和 CLI 不归回收集合管理。

卸载先停用，事务删除配置、授权、布局和注册记录，提交后删除包。失败保留可修复的停用状态。连续两次启动未到达就绪标记时，下一次自动进入安全模式；`--safe-mode` 可直接跳过激活。安全模式只开放宿主管理界面，用户禁用问题插件后正常重启。

## 4. IPC 与事件设计

Tauri capabilities 分开配置控制中心、监控和 Dock 窗口。仅加载打包资源，设置 CSP，禁用远程导航、通用 shell 与通用文件系统接口。宿主依据实际调用窗口和内部注册表确定身份。控制中心可管理多个插件，必须额外验证目标已启用、授权范围和对象归属；前端传入的插件 ID 只用于查找。

| 命令（拟定） | 输入 | 输出与校验 |
| --- | --- | --- |
| `plugin_prepare` / `plugin_commit` | 目录条目或文件选择凭据 / 一次性确认 ID | 展示安装预览；确认绑定包摘要、权限和当前窗口，超时或状态变化重新预览 |
| `plugin_set_enabled` / `plugin_remove` | 插件 ID、期望状态或确认 ID | 返回状态快照和依赖冲突列表 |
| `layout_save` | 组件 ID、逻辑坐标、锁定与可见性 | 校验所属实例和屏幕边界，返回修正后布局 |
| `metrics_subscribe` | 采样间隔枚举 | 仅向所属监控窗口发送快照，窗口销毁时自动退订 |
| `dock_launch` | 固定条目 ID | 重新验证本地可执行文件，禁止附加参数 |
| `ai_launch` | 项目 ID、适配器 ID、请求 ID | 返回 `confirmation_required`、`process_started` 或明确错误，禁止任意命令字符串 |

事件信封 `{version, topic, owner, generation, seq, payload}` 由宿主构造，按接收权限定向投递。`metrics.snapshot` 只保留最新一帧，管理事件 `plugin.state_changed`、`display.changed` 丢失时通过主动查询恢复。`ai.process_started` 只含请求 ID 和工具类型。后续通过原生 API 获取可靠会话事件后，再允许看板娘订阅脱敏结果。任何事件均不能替代操作授权。

统一错误结构 `{code, messageKey, retryable, traceId}`。例如 `PACKAGE_UNTRUSTED` 更换官方包、`DEPENDENCY_IN_USE` 展示依赖列表、`PROJECT_MISSING` 重新选择目录、`TOOL_CHANGED` 重新确认程序、`SPAWN_FAILED` 展示脱敏系统错误。日志只写错误码、模块、耗时和随机追踪号。

## 5. Windows 关键实现

### 5.1 托盘、布局与 Dock（HOST-01、LAY-01、DOCK-01）

- 单实例启动，普通重复启动聚焦控制中心；已运行实例收到安全启动请求时提示安全重启。托盘先于插件创建，开机启动只显示托盘和已启用组件。关闭控制中心销毁其 WebView，重新打开从 Rust 恢复快照。显式退出停止插件、提交待写布局、移除托盘并退出。
- 普通无边框透明浮窗，默认不强制置顶，不依赖 Explorer 私有窗口层级。Dock 默认位于工作区底部居中，避开系统任务栏，条目溢出时横向滚动。验证 Win+D、全屏应用与任务栏自动隐藏行为；首版允许组件随系统“显示桌面”最小化，可经托盘恢复。
- 使用显示器稳定标识、相对工作区原点的逻辑坐标和尺寸；跨屏时按目标 DPI 换算，支持负坐标。拖动结束后保存。显示器移除时临时映射到主屏可见范围，用户未移动时保留原屏偏好。全局隐藏采用临时标志，与单组件可见性分开。
- Dock 使用系统文件选择器添加本地 `.exe`，提取图标并缓存；路径变化须重新绑定。启动时使用已验证的绝对路径和程序目录，移除只删除条目。首版不解析 `.lnk`、脚本或自定义命令行。

### 5.2 监控（MON-01）

`sysinfo` 实例跨周期复用。CPU 取两次采样之间的全机使用率；内存按总量减可用量展示，内部统一字节，UI 显示 GiB。使用单调时钟判断数据过期，首帧及睡眠恢复后重新预热。所有订阅共享最快所需周期，按各自频率下发。隐藏、停用或窗口断开后退订，最后一个订阅消失时停止任务。

### 5.3 AI 工具启动（AI-01、AI-02）

1. 适配器声明 `detect` 与 `launchInteractive`。发现阶段仅查找已知安装位置及 PATH 中的绝对目录，排除空项与当前项目目录，不运行候选程序。用户也可以从系统对话框定位本地工具。
2. 首版优先支持原生 `opencode.exe`、`codex.exe`。仅发现 npm `.cmd` 或 PowerShell 包装脚本时，引导用户定位受支持的原生发行文件。原型期记录两种工具的可用版本和安装来源，若无法找到可用发行方式，则暂停对应验收并修订适配器。
3. 项目通过系统目录选择器绑定。启动前重新解析真实路径，确认目录存在、工具和项目身份未变化。首次组合或程序更新、目录重定向后显示完整路径重新授权。项目内配置可能影响 CLI 行为，确认页提示仅使用可信仓库。
4. Rust 以绝对程序路径创建进程，设置独立 `current_dir` 为项目目录，使用 Windows `CREATE_NEW_CONSOLE` 并验证标准输入输出连接到新控制台。两个工具先用无参数交互入口，禁止拼接 shell 字符串、切换宿主全局目录、传递 XStar 密钥或关闭工具自带的审批策略。
5. 对同一组合设置进行中互斥和 800 ms 防重复窗口。创建成功才更新最近列表；记录写入失败时提示“进程已启动，最近记录未保存”，禁止自动再次启动。宿主退出不终止外部进程。CLI 退出状态、登录状态和会话 ID 首版均不作为业务状态。

后续增加 `resume / listSessions / subscribe` 能力，按适配器逐项声明。OpenCode 可通过官方 API 接入，认证信息留在可信后端；事件断线后重新订阅并重新拉取状态。Tauri WebView 不假设存在 Node 运行时。DeepSeek Harness 的包名和调用方式待核实。

## 6. 存储与隐私

数据放入当前用户的应用本地数据目录，按系统用户权限保护。SQLite 启用外键，写入串行化；迁移前创建一致性备份，迁移失败回滚并进入只读诊断，禁止自动清空重建。

| 表 | 主键及主要字段 | 生命周期 |
| --- | --- | --- |
| `plugins` | `id`, version, digest, enabled, last_error_code | 保存期望状态，启动后重建运行态 |
| `grants`、`settings` | `(plugin_id, key)`, value_json | 随插件删除；停用期间权限不可调用 |
| `layouts` | `(plugin_id, component_id)`, monitor_key, x, y, w, h, locked, visible | 拖动完成、显隐变更和退出时保存 |
| `dock_items` | `id`, owner, exe_path, sort_order | 只管理引用，排序整批事务更新 |
| `projects` | `id`, owner, canonical_path, display_name | 本地目录去重，删除仅移除引用 |
| `tools` | `provider_id`, exe_path, fingerprint | 程序更新使旧组合授权失效 |
| `recent_launches` | `(project_id, provider_id)`, launched_at | 最近 10 项，可单独移除或清空，删除项目或适配器时级联删除 |

宿主设置另存 `host_settings`。路径保存在本地数据库，默认未提供数据库级加密；不保存提示词、终端输出、API 密钥或项目内容。日志限制单文件 2 MiB，保留 3 份，本地轮转，默认不上传。清除最近记录保留项目配置。卸载插件不触碰外部工具、项目或原始程序。

## 7. 实施顺序与验证

| 阶段 | 交付与通过条件 |
| --- | --- |
| M0 技术验证 | 在干净 Windows 账户验证双透明窗口、混合 DPI、WebView2 资源开销；用两个真实 CLI 验证特殊路径、可输入、退出宿主后独立存活。记录兼容版本和失败条件 |
| M1 宿主与管理 | 完成 HOST-01、PLG-01、PLG-02、SAFE-01。用测试插件演练安装中断、损坏包、安全启动和空白状态恢复 |
| M2 桌面功能 | 完成 LAY-01、MON-01、DOCK-01。验证拔屏、锁屏恢复、50 次启停、隐藏后无采样、应用条目失效 |
| M3 AI 工作空间 | 完成 AI-01、AI-02。覆盖缺工具、错误路径、双击、两个项目并发和托盘快捷启动 |
| M4 发布候选 | Windows 10 22H2 与 Windows 11 x64 普通账户验证安装和卸载；检测 WebView2 Runtime，缺失时提供官方安装指引。执行 PRD 全部用例及性能复测 |

**自动化**：Rust 单测覆盖依赖图、权限范围、坐标换算和采样调度；集成测试使用临时 SQLite 和模拟平台，在包落盘及事务提交之间注入失败。测试用控制台程序回报实际目录、参数及交互能力。Vue 组件测试覆盖空状态、失败恢复、重复点击与键盘确认。真实 CLI 的授权和首次登录保留人工冒烟测试。

**性能测量**：按 PRD 基准机，启动以创建宿主进程至控制中心首次可交互标记计时，完全退出后重复 30 次，报告 P95，另列重启系统后的首次耗时。空闲测量预热 60 秒，每秒采样 10 分钟；CPU 按全机逻辑核心归一化，私有工作集统计宿主和归属它的 WebView2 进程，剔除外部程序。8 小时稳定性测试记录窗口、句柄、订阅数和内存趋势。超预算时分别测量空宿主、单组件和双组件，定位增量来源。

## 8. 后续扩展及风险

- **第三方插件**：先定义签名、撤销、兼容范围和回滚策略；引入受限运行时或系统级沙箱、资源配额、独立 IPC 和安全审查。当前的清单校验与窗口权限不足以执行任意第三方代码。
- **桌面整理**：独立插件维护应用索引与虚拟分组，按授权向 Dock 分享应用 ID。开始菜单、快捷方式解析由平台层实现，初期只读。
- **看板娘**：单独的角色窗口复用布局管理，原型验证逐区域输入命中、休眠降帧和全屏暂停；先使用有明确授权的 2D 素材。提醒点击只能导航到可信页面。
- **跨平台**：抽象 `DisplayService`、`ApplicationLauncher`、`TerminalLauncher`、`MetricsSource`，查询 `absolutePositioning`、`windowEnumeration` 等能力。Wayland 缺少定位能力时将组件展示为普通窗口；macOS 涉及辅助功能时单独说明授权。未验证的平台不加入清单支持列表。

## 9. 实施参考

- [Tauri 2 权限与 capabilities](https://v2.tauri.app/security/capabilities/)
- [Windows 进程创建标志](https://learn.microsoft.com/windows/win32/procthread/process-creation-flags)
- [OpenCode CLI](https://opencode.ai/docs/cli) · [OpenCode Client](https://opencode.ai/docs/build/client)
- [Codex CLI](https://developers.openai.com/codex/cli/)
