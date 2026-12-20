# XStar Desktop 技术架构

## 1. 总体结构

XStar Desktop 由一个 Tauri 原生进程、多个 Vue WebView 页面和少量主题工坊脚本组成。窗口职责保持分离：

```text
Windows Shell
  ├─ XStar Desktop        主桌面与卡片
  ├─ XStar Panel          开始、设置、窗口选择、分组管理等页面
  ├─ XStar Dock           独立 Dock 原生窗口
  └─ XStar Taskbar        可选的独立任务栏窗口

Vue 页面
  ├─ App.vue              应用协调器、页面导航、跨窗口事件
  ├─ DockWindow.vue       独立 Dock 的视图、拖动、排序、托盘展开
  ├─ dockTasks.ts         运行窗口枚举、分组和窗口操作队列
  ├─ StartMenu.vue        启动台和搜索
  ├─ ControlCenter.vue    设置和插件页面
  ├─ GroupManager.vue     桌面分组与 Dock 固定项管理
  └─ pageWindow.ts        页面窗口尺寸和位置记忆

Rust/Tauri
  ├─ main.rs              命令注册、启动、维护循环、指标采样
  ├─ desktop.rs           桌面窗口、页面窗口和页面布局
  ├─ bar.rs               Dock/任务栏窗口、位置、尺寸、层级和裁剪
  ├─ tasks.rs             Windows 窗口枚举、激活、最小化和图标
  ├─ launcher.rs          AppsFolder、程序身份、启动和图标
  ├─ desktop_files.rs     桌面文件枚举和打开
  ├─ file_actions.rs      文件复制、剪切、重命名和回收站操作
  └─ store.rs             SQLite 配置、迁移、校验和事务提交
```

## 2. 窗口职责

- `main` 是桌面渲染窗口，保持非置顶，用于壁纸、桌面文件、卡片和时钟。
- `panel` 是按需显示的页面窗口。它承载开始、设置、插件、分组、资源、AI 和窗口选择页面。`pageWindow.ts` 记录每个页面的正常窗口位置和尺寸。
- `desktop-dock` 是 Dock 的唯一 owner。Dock 的拖动、排序、运行窗口切换、系统区展开都在这个窗口完成，原生尺寸由 `.dock-frame` 的实际尺寸反馈给 Rust。
- `dock` 是可选的 XStar 任务栏窗口。启用后，独立 Dock 隐藏，避免两个任务栏同时响应输入。
- Windows 任务栏由 `Shell_TrayWnd` 的原生动作恢复或隐藏，页面层只负责发出动作请求。

## 3. 前端状态边界

- `App.vue` 负责跨页面的协调状态：插件、配置、当前页面、页面历史、当前项目、主题工坊和窗口事件。
- `dockTasks.ts` 是所有 Dock/任务栏/开始菜单窗口数据的共享源。它把 Windows 窗口按应用身份分组，并保留稳定的 Dock 顺序。
- `DockWindow.vue` 只负责独立 Dock 的输入和布局。它通过 `invoke` 请求原生几何操作，通过 `BroadcastChannel('xstar-pages')` 接收主题预览和页面状态。
- `programs.ts` 管理应用目录、固定项身份解析、图标和启动回退。
- `fileLibrary.ts` 管理桌面文件索引与文件身份。
- 页面之间通过 `openPage` 进入统一导航入口。面板页面使用返回栈，浏览器式 Esc 也会先返回上一页，再关闭面板。

## 4. 窗口操作流程

### Dock 点击应用

1. `DockWindow.vue` 或 `App.vue` 传入窗口句柄和进程 ID。
2. `useDockTasks` 为每个窗口句柄建立串行操作队列。
3. 点击会立即更新本地 active 状态，连续点击不需要等待轮询。
4. Rust 在执行前重新校验 HWND、PID、窗口可见性和窗口类型。
5. 1.5 秒轮询返回真实状态后，前端清理对应的乐观状态。

### 多窗口

1. 同一应用的窗口被归入同一 `DockItem`。
2. 单窗口点击执行激活/最小化切换。
3. 多窗口点击进入 `windows` 页面或 Dock 内部选择弹层。
4. 选择具体窗口调用 `activate_window`，成功后返回调用前的页面。

### Dock 拖动和排序

- Dock 空白背景负责移动原生窗口，按钮区域保留点击和排序手势。
- 固定应用使用 Pointer Events 和窗口捕获，排序过程更新临时顺序，释放后通过 `save_layout` 一次提交。
- Rust 保存边缘和百分比偏移，并在 Dock 尺寸变化时保持当前边缘锚点。

## 5. Rust 与持久化边界

- 所有配置写入通过 `store.rs` 的事务提交完成。
- `save_layout` 带有 previous 版本检查，防止多个 WebView 互相覆盖布局。
- Rust 命令只返回前端需要的数据，窗口激活使用 HWND/PID 二次校验。
- `bar.rs` 负责原生窗口位置、大小、层级、透明区域裁剪和任务栏恢复。
- 主题由 `apply_theme` 持久化；主题工坊调整时通过 BroadcastChannel 发送实时预览，应用后再广播 `themeChanged` 让各窗口重新读取配置。

## 6. 生命周期

1. Tauri 启动 Store，完成迁移和安全模式判断。
2. 创建桌面窗口并准备独立 Dock。
3. 主桌面加载配置、插件和主题，启动维护循环与指标采样。
4. Dock 加载固定项，开始窗口轮询并监听主题预览。
5. 插件、布局、主题和 Dock 位置变更通过事件或 BroadcastChannel 同步。
6. 退出、隐藏桌面或停用 Dock 时，Rust 统一隐藏相关原生窗口并清理状态。

## 7. 验证重点

- 编译：`pnpm build`、`cargo check -p xstar --features custom-protocol`
- Rust 测试：`cargo test -p xstar --features custom-protocol`
- 运行：独立 Dock 可见性、层级、拖动、尺寸、系统区、多窗口选择、快速连续点击和重启位置恢复
- 页面：开始 → 设置 → 插件/分组 → 返回 → 开始，确认页面栈和窗口尺寸记忆
- 配置：固定项排序、主题实时预览、任务栏开关、Windows 任务栏恢复和安全模式

