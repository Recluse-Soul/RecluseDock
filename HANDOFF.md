# RecluseDock 开发交接文档

> 交接时间：2026-12-30 16:25（Asia/Shanghai）  
> 项目目录：`D:\A-Zhao\Recluse\RecluseDock`  
> 目标 ID：`goal-2360683a-bb43-409f-9874-1fc4019f1257`（已按用户要求暂停，phase = paused，revision 8）  
> 本节点：**托盘镜像（含溢出区、真实点击转发、接管任务栏时抓取）已完成并验证；DWM 实时预览已完成并验证；HarmonyOS 图标素材已接入。**

---

## 0. 给接手的 Agent 的 30 秒摘要

1. 项目是 **Rust + Tauri 2 + WebView2** 的 Windows 11 仿 HarmonyOS Dock，代码全部在 `D:\A-Zhao\Recluse\RecluseDock`，**目前没有 git 仓库、README、release 构建或安装包**。
2. 当前可执行文件：[reclusedock.exe](D:/A-Zhao/Recluse/RecluseDock/src-tauri/target/debug/reclusedock.exe)（**debug 构建**，前端资源编译时嵌入二进制，改 `ui/` 后必须重新 `cargo build`）。
3. 应用当前**未运行**；原生 Windows 任务栏**已恢复可见**；接管日志已删除；用户配置已重置为首次运行状态（见第 10 节）。
4. 已实现并验证：底部栏与胶囊形态、开始按钮唤起原生开始菜单、自绘搜索（应用/文件名/文本内容）、九宫格抽屉、固定项启动/切换/最小化/运行圆点、日历、深浅主题、**DWM 实时悬停预览**、**Windows 11 托盘镜像（可见图标 + 溢出区 + 左键/右键转发）**、任务栏接管与恢复、自启动注册、托盘菜单、单实例。
5. 尚未开始：**形态 B 顶部栏 + 通知中心**、**控制中心真实系统能力（Wi‑Fi/蓝牙/音量/麦克风/音频设备）**、`show_labels`、`auto_hide`、`hide_in_fullscreen` 的实际逻辑。`mode:"b"` 目前不能使用（只改了锚点，没有顶部栏 UI）。
6. 高优先级收尾：重跑 `smoke-m1.mjs`（最新改动后尚未重跑）、补托盘/预览测试、清理 `_smoke/` 与根目录日志、写 README、初始化 git、release 构建。

---

## 1. 运行与调试方式

### 1.1 构建

```powershell
cd D:\A-Zhao\Recluse\RecluseDock
$env:DOTNET_STARTUP_HOOKS = $null
cd .\src-tauri
cargo build --features tauri/custom-protocol
# 或 npm run build（= tauri build --no-bundle；当前 bundle.active=false，不产安装包）
```

- Debug 增量构建约 6–10 秒；首次新增 windows crate feature 时会重编译 `windows 0.62`（约 40 秒）。
- 当前仅有 12 个 unused warning（`win32.rs` 的未使用导入/函数、`config::exists`、`SearchCtl::next_request`），无 error。
- `src-tauri/target/release/` 下没有 release 可执行文件。

### 1.2 启动开发实例（开启 WebView2 远程调试）

```powershell
$exe = Resolve-Path .\src-tauri\target\debug\reclusedock.exe
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
$p = Start-Process -FilePath $exe -WorkingDirectory (Split-Path $exe) -PassThru `
  -RedirectStandardError 'D:\A-Zhao\Recluse\RecluseDock\dock-err.log' `
  -RedirectStandardOutput 'D:\A-Zhao\Recluse\RecluseDock\dock-out.log' -WindowStyle Hidden
```

- CDP 目标：`http://127.0.0.1:9222/json`，页面 `http://tauri.localhost/`。
- 可用脚本：
  - `node scripts/cdp-eval.mjs "<JS表达式>"`：在页面内执行表达式（支持 `awaitPromise`）。
  - `node scripts/cdp-shot.mjs <输出.png>`：CDP 截 WebView（不含原生预览宿主和桌面）。
  - `node scripts/smoke-m1.mjs`：M1 冒烟（15 项），需应用运行且 CDP 9222 可用。
  - `scripts/icon-contact-sheet.py`：生成图标总览 `_smoke/icons-contact.png`（Python/PIL 脚本，用 bundled Python 运行，不是 Node）。
- 截图要看原生窗口/透明叠加时，用 PowerShell `System.Windows.Forms` + `CopyFromScreen` 截整屏（示例见本轮验证记录）。
- 自动化测试中操作页面：`window.__recluseDock = { openPanel, closePanel, refreshState, refreshTray, state }`。
- 页面内调用 Rust 命令：`window.__TAURI__.core.invoke("命令名", { camelCase参数 })`。

### 1.3 数据与配置

- 配置目录：`%LOCALAPPDATA%\RecluseDock\Harmony`
  - `config.json`、`config.json.bak`、`taskbar-takeover.json`。
- **故意与旧 .NET 版 RecluseBoard 隔离**：旧程序占用 `%LOCALAPPDATA%\RecluseDock`，里面还有很多旧文件，**不要删除或覆盖它们**；本程序只使用其下 `Harmony` 子目录。
- 当前 `config.json` 内容（交接时点）：

```json
{
  "version": 1,
  "settings": {
    "mode": "a",
    "bar_form": "full",
    "take_over_taskbar": false,
    "icon_size": 44.0,
    "show_running_dot": true,
    "show_labels": false,
    "hover_preview": true,
    "hover_zoom": true,
    "auto_hide": false,
    "theme": "light",
    "search_files": true,
    "search_content": true,
    "clock_seconds": false,
    "hide_in_fullscreen": true,
    "tray_mirror": true,
    "search_roots": []
  },
  "pinned": [],
  "drawer": []
}
```

### 1.4 任务栏接管的应急恢复

如果异常退出后任务栏保持隐藏（`taskbar-takeover.json` 残留）：

```powershell
cd D:\A-Zhao\Recluse\RecluseDock
.\src-tauri\target\debug\reclusedock.exe --restore-shell
```

该命令会显示任务栏、恢复日志里记录的 AppBar 状态并删除日志；也可重新启动本程序，`recover_at_startup()` 会自动恢复。

---

## 2. 产品目标与已确定决策

- 技术栈：**Rust + Tauri 2（Rust 核心 + WebView2 前端）**，仅支持 Windows 11。
- 形态 A（底部一体化栏）：
  - 左：圆形开始按钮（唤起 **Windows 原生开始菜单**，用 `SendInput` 发送 Win 键），搜索胶囊（点击变圆角输入框，**搜索输入与结果 UI 全部自绘**，含应用、文件名、文本内容搜索）。
  - 中：九宫格抽屉入口 + 固定应用/文件夹；**抽屉只保存路径映射，不移动/修改文件**；可拖拽排序、从抽屉固定到 Dock、拖文件到窗口添加；运行圆点；点击启动/切换/最小化；**悬停 DWM 实时预览**。
  - 右：**Windows 通知区域真实图标镜像（含溢出区）**、时间日期（点击弹出时间+日历）、控制中心（真实能力尚未做完）。
- 形态 B（顶部置顶）：顶部左侧通知中心入口、右侧时间/状态（托盘镜像）/控制中心；底部保留开始/搜索与 Dock；**无小艺助手**；通知中心入口保留但**不显示未读徽标/红点**。**尚未实现**。
- 首版不做 RecluseBoard 的壁纸、灵动岛、桌面组件、音乐、便签、剪贴板等。
- 系统托盘镜像策略：**左键通过 UIA Invoke 转发；右键通过 `IUIAutomationElement3::ShowContextMenu` 尽力而为**（已实测可用）。
- 图标来源：工作区 `icons/` 下 37 个 256×256 PNG（从 HarmonyOS 7.0 相关公开资料提取，另有 2 个重绘近似 SVG）。**仅个人研究/原型使用，分发前需确认版权/许可**；`ui/assets/harmony/` 只复制了当前需要的 11 个（见第 4 节）。
- Goal 工具：用户说“继续”后目标会被恢复为 active；用户说暂停/进入高峰时用 `update_goal` 的 `pause`。**模型不能 resume paused goal**，除非工具已允许/用户恢复。

---

## 3. 当前完成度总表

| 模块 | 状态 | 说明 |
|---|---|---|
| Tauri 工程骨架 | ✅ | `src-tauri/tauri.conf.json`：窗口 `dock`，透明、无边框、置顶、skipTaskbar、`focus:false`、`withGlobalTauri:true` |
| 配置与数据隔离 | ✅ | `config.rs`：版本化 JSON、原子写、`.bak`；数据目录 `...\RecluseDock\Harmony` |
| DPI 适配 | ✅ | 前端以 `window.devicePixelRatio` 为准并传给 `set_surface(..., scale)`；解决了 110% 缩放下栏高少 6px |
| 开始按钮 | ✅ | `win32::open_start_menu()` 发送 Win 键；**尚需实机手测原生开始菜单正常弹出** |
| 自绘搜索 | ✅ 基本可用 | 应用索引（开始菜单扫描 + `Get-StartApps` 补 Win11 商店应用）、文件名搜索、文本内容搜索；流式事件、取消、↑↓/Enter/Esc、IME 组合态 |
| 文件内容搜索 | ✅（有边界） | 按根目录并发扫描；文本前 512KB；文件 <2MB；UTF-8/UTF-16LE BOM；**默认仅 Desktop/Documents/Downloads**，可在设置里添加额外目录 |
| 九宫格抽屉 | ✅ 主流程已验证 | 添加、固定到 Dock、从抽屉固定/移除、拖拽排序、拖到 Dock 固定；空态 UI 已改为 HarmonyOS 应用中心图标 |
| Dock 固定项 | ✅ 主流程 | 图标提取、启动/激活/最小化、运行/前台圆点、拖拽排序、`.lnk` 解析 exe；Store 应用启动尚未实机验证 |
| 悬停放大 | ✅ | `hover_zoom` 已接入 CSS 变量 `--hover-scale` |
| **DWM 实时预览** | ✅ 本轮完成 | 原生宿主窗口 + `DwmRegisterThumbnail`；300ms 延迟；保持/自动隐藏；点击激活源窗口；设置项已补 |
| **系统托盘镜像** | 🟡 主流程可用，有已知限制 | UIA 枚举可见/隐藏托盘图标，PrintWindow 截真实像素，左键/右键转发，接管时也能抓取；详见第 4、7 节 |
| 时间与日历 | ✅ | 每秒时钟、月历、今天高亮、翻月、Esc 关闭 |
| 控制中心 | 🟡 仅占位 | 电池真实数据（无电池时显示“台式机”并隐藏电量入口）+ Wi‑Fi/蓝牙/声音三个跳 Windows 设置页的卡片；**音量、麦克风、音频输入输出、真实 Wi‑Fi/蓝牙未做** |
| 形态 B 顶部栏 | ❌ | 设置中仍是禁用占位；没有第二个窗口/顶部 UI/通知中心；`mode:"b"` 不要设，否则布局会异常 |
| 通知中心 | ❌ | 未接入 `UserNotificationListener` 或任何通知源 |
| 任务栏接管 | ✅ 主流程已验证 | 记录 AppBar 原状态、设 ABS_AUTOHIDE、隐藏任务栏窗口；异常强杀后重启自愈；正常退出/恢复按钮还原；**仅主显示器** |
| 自启动 | 🟡 已写 | `HKCU\...\Run` 写 `"exe" --startup`；尚未找机会重启验证 |
| 系统托盘菜单/单实例 | ✅ | 显示隐藏、搜索、抽屉、设置、恢复任务栏、退出；再次启动会显示 Dock |
| 设置面板 | 🟡 多数可用 | 栏形态、主题、图标大小、悬停放大、悬停实时预览、托盘镜像、运行指示、时钟秒、文件/内容搜索、搜索范围、任务栏接管、开机自启、恢复任务栏、退出；日期/版本/退出卡片 |
| HarmonyOS 图标素材 | 🟡 本轮接入一部分 | `ui/assets/harmony/` 11 个；开始键/搜索/应用中心/电池/WiFi/音量已用；铃铛/时钟/日历/设置/展开箭头已复制供后续用；其余在 `icons/` 未用 |
| 文档/打包/git/发布 | ❌ | 无 README、无 git、无 release、无安装包；本文件是首份交接文档 |

---

## 4. 本轮实际完成的操作（按时间顺序）

### 4.1 图标素材接入（约 15:30–15:35）

- 先看参考图 `HarmonyImages/`：HarmonyOS 底栏是浅色半透明玻璃 + 深色单色图标；开始按钮是“圆环”，搜索是“带星光的放大镜”，应用抽屉入口是蓝色四宫格。
- 生成总览图 `_smoke/icons-contact.png`（脚本 `scripts/icon-contact-sheet.py`）。
- 复制以下文件到 `ui/assets/harmony/`（重命名为 ASCII）：

| 源文件（`icons/`） | 复制为（`ui/assets/harmony/`） | 用途 |
|---|---|---|
| `启动菜单圆圈.png` | `start-ring.png` | 开始按钮 CSS mask（跟随主题色） |
| `小艺搜索放大镜.png` | `search.png` | 搜索胶囊 CSS mask |
| `应用中心.png` | `app-center.png` | Dock 抽屉入口图标、抽屉空态 hero |
| `电池.png` | `battery.png` | 控制中心电池卡片（深色主题用 `.mono` 反色） |
| `WiFi.png` | `wifi.png` | 控制中心 Wi‑Fi 卡片 |
| `音量.png` | `sound.png` | 控制中心声音卡片 |
| `通知铃铛.png` | `bell.png` | 供形态 B 通知中心后续使用 |
| `时钟.png` | `clock.png` | 备用 |
| `日历.png` | `calendar.png` | 备用 |
| `设置.png` | `settings.png` | 备用 |
| `展开箭头.png` | `chevron-up.png` | 托盘溢出按钮 CSS mask |

- `ui/app.js`：
  - `paintStaticIcons()` 不再给开始/搜索 glyph 填内联 SVG（由 CSS mask 负责），仅保留控制中心按钮的 sliders 和搜索清除的 close。
  - `renderDock()` 的抽屉按钮改为 `<img class="dock-icon grid-icon" src="assets/harmony/app-center.png">`。
  - 抽屉空态 hero 改为 `<img src="assets/harmony/app-center.png">`。
  - 控制中心电池/WiFi/声音卡片改为 `<img class="cc-img mono" ...>`。
- `ui/styles.css`：
  - `.orb-btn` 去掉蓝色渐变，改为透明底 + hover 灰底；`.orb-glyph` 用 26×26 mask `start-ring.png`，`background-color: currentColor`。
  - `.search-glyph` 用 20×20 mask `search.png`，背景随 `currentColor`；`.search-pill.searching .search-glyph` 用 accent。
  - `.grid-btn .dock-icon` 去掉紫色渐变，使用真实 PNG。
  - `.drawer-empty .hero` 去掉渐变/内阴影，直接显示图标并保留淡蓝阴影。
  - 新增 `.drawer-empty .hero img`、`.cc-img`、`body[data-theme="dark"] .mono { filter: invert(1) brightness(1.35); }`。
- 验证：`document.querySelector('img.grid-icon').naturalWidth === 256`，计算样式中的 mask URL 指向 `http://tauri.localhost/assets/harmony/start-ring.png`、`search.png`，图片均加载成功。
- 注意：`ICONS` 对象里的 `start`、`search`、`grid`、`gridBig` 等旧内联项仍在，未使用但无害；`icons/` 原文件未动。

### 4.2 DWM 实时预览（约 15:36–15:45）

**新增 `src-tauri/src/preview.rs`**：

- 独立线程创建 `RecluseDockPreviewHost` 顶层窗口：
  - `WS_POPUP`、`WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`；创建后隐藏，线程跑 `GetMessageW` 消息循环。
  - 宿主窗口大小逻辑 360×250 CSS px，按 `scale` 换成物理像素（当前机器 396×275）。
  - 顶部 40px 标题区由 GDI 绘制（`Microsoft YaHei UI`），背景深色 `#1e222e`，标题白字；DWM 缩略图覆盖在标题下方的区域。
  - `DwmSetWindowAttribute(DWMWA_WINDOW_CORNER_PREFERENCE=33, DWMWCP_ROUND=2)` + `SetWindowRgn(CreateRoundRectRgn)` 做圆角。
  - DWM 注册：`DwmRegisterThumbnail(host, source, &mut thumb)`；属性 `DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY`，`fSourceClientAreaOnly=1`、`fVisible=1`、`opacity=255`；目标矩形 `rcDestination = [8, 48, w-8, h-8] * scale`。
  - 显示时 `SetWindowPos(HWND_TOPMOST, ..., SWP_NOACTIVATE|SWP_SHOWWINDOW)`、`ShowWindow(SW_SHOWNOACTIVATE)`、`SetTimer(host, 1, 120, None)`、`InvalidateRect`。
  - 隐藏时 `DwmUnregisterThumbnail`、`KillTimer`、`ShowWindow(SW_HIDE)`。
- **死锁修复（关键）**：
  - 最初 `show()` 在持有 `Mutex<PreviewCtl>` 时调用 `SetWindowPos/ShowWindow`，宿主线程同步处理 `WM_PAINT` 时又 `lock()` 同一把锁，造成进程卡死（`Responding=False`）。
  - 修复：`WndProc` 处理 `WM_PAINT/WM_TIMER/WM_LBUTTONUP/WM_DESTROY` 时一律用 `try_lock_ctl()`；拿不到锁就只画背景/跳过，绝不阻塞。命令线程继续用 `lock_ctl()`。
  - 修复后实测进程 `Responding=True`，宿主窗口正常显示。
- **悬停保持逻辑**：
  - `PreviewCtl` 保存 `hover_rect`（Dock 项在屏幕坐标中的矩形，3px 余量）与当前源窗口/缩略图。
  - 120ms 定时器：若源窗口消失/最小化则隐藏；否则用 `GetCursorPos` + `WindowFromPoint`：光标在宿主窗口内 **或** 在 `hover_rect` 内 → 保持并清零 `outside_since`；否则超过 `HIDE_GRACE=420ms` 隐藏。
  - `hide()`（前端调用）会先检查光标是否在宿主窗口内，若是则忽略；`hide_force()` 无条件隐藏。
  - 点击宿主窗口（`WM_LBUTTONUP`）→ `win32::activate(source)` + `hide_force()`，即点击预览切回目标窗口。
- **命令与前端**：
  - `commands::show_preview(window, state, id, anchor_x, scale, item_left, item_top, item_right, item_bottom)`：读配置确认 `hover_preview` 与固定项 exe；`win32::list_windows()` 中找第一个同 exe 且未最小化的窗口；调 `preview::show(dock_hwnd, win.hwnd, win.title, anchor_x, scale, item_rect)`。无窗口则 `preview::hide()` 并返回 Ok。
  - `commands::hide_preview()` → `preview::hide()`。
  - 注册进 `lib.rs` invoke_handler；`quit_app` 与 `RunEvent::ExitRequested/Exit` 调 `preview::hide_force()`。
  - `ui/app.js` 状态增加 `previewTimer/previewHideTimer/previewId`；新增 `cancelPreviewHideTimer()`、`hidePreviewNow()`、`schedulePreview(item)`、`releasePreview()`、`bindDockHover()`：
    - `pointerover` 固定项且 `hover_preview` 且无 panel、item 有 exe → 清 hide timer，300ms 后 `invoke("show_preview", {id, anchorX, scale, itemLeft, itemTop, itemRight, itemBottom})`。
    - `pointerout/pointerleave` → `releasePreview()`：260ms 后 `invoke("hide_preview")`（给光标进入预览宿主留时间；后端若发现光标在宿主内会忽略）。
    - `pointerdown` → `hidePreviewNow()`。
    - `openPanel()` 开头、`applyConfig()` 当 `hover_preview=false` 时调用 `hidePreviewNow()`。
  - 设置面板新增 `toggleRow("hover_preview", "悬停实时预览", ...)`；之前只有后端字段和 `hover_zoom`，没有这个开关。
- **实测证据**（2026-12-30 15:40–15:45）：
  - 固定 `explorer.exe`，将物理光标移到 Dock 项中心（1322,1358），派发 `pointerover`，约 1 秒后宿主窗口 `RecluseDockPreviewHost`：`visible=True`，窗口矩形 `(1124,1036)-(1520,1311)` = 396×275；整屏截图能看到 Explorer 文件资源管理器的真实缩略图和标题（“icons - 文件资源管理器”）。
  - 光标移开 900ms 后 `hostVisible=False`；重新 hover 后 `visible=True`；光标移到预览窗口中央保持 850ms 后仍 `visible=True`；点击预览后预览隐藏，前台窗口从 Edge 变为“icons - 文件资源管理器”。
  - 预览宿主创建后进程始终 `Responding=True`。
- **限制**：只挑第一个未最小化的同 exe 窗口（不显示同应用多窗口选择器）；最小化窗口不显示预览；`DwmRegisterThumbnail` 失败时前端静默（console 都未打）；仅对固定应用（有 exe）生效，文件夹/无 exe 的 Store 应用不显示；预览宿主只有一个，切换 item 时先 re-register 新源；未针对多显示器/不同 DPI 多屏做完整适配；`hide_preview` 的 260ms/原生 420ms 是经验值。

### 4.3 系统托盘镜像（约 15:46–16:22，最大的一块）

**调研结论（Windows 11 当前机器，2560×1440，110% 缩放）**：

- `Shell_TrayWnd` 的 UIA 后代有 36 个 Button；通知区域按钮的类名是 `SystemTray.*`：
  - 应用图标：`SystemTray.NormalButton`，automationId 常见 `NotifyItemIcon`。
  - 系统图标：`SystemTray.AccentButton`（网络）、`SystemTray.OmniButtonRight`（音量）、`SystemTray.NormalButton`（输入指示）等。
  - 时钟：`SystemTray.OmniButton`，aid `SystemTrayIcon`。
  - 显示桌面：`SystemTray.ShowDesktopButton`。
  - 折叠按钮：aid `SystemTrayIcon`、class `SystemTray.NormalButton`、name 含“显示隐藏的图标”。
- 隐藏图标位于独立顶层窗口 `TopLevelWindowForOverflowXamlIsland`（标题“系统托盘溢出窗口。”），需要先 UIA Invoke 折叠按钮才会出现；枚举到 9 个隐藏按钮（本次运行中排除 RecluseDock 自己后为 8 个），每项 40×40 物理像素。
- **PowerShell `FindWindowW` 的坑**：PowerShell 里 `$null` 作为 string 参数可能被编组为空字符串而不是 NULL，导致找不到窗口；Rust 端 `FindWindowW(class, null())` 是正常的。PowerShell 探测最好用 `EnumWindows` 或 `[IntPtr]::Zero`。
- **PrintWindow 测试**：对可见任务栏 `PrintWindow(hwnd, hdc, 2 /*PW_RENDERFULLCONTENT*/)` 能抓到含图标的 2560×48 图；任务栏 `ShowWindow(SW_HIDE)` 隐藏后 PrintWindow 是全黑（不可用）；把任务栏临时显示、即使被置顶 Dock 覆盖，PrintWindow 仍能抓到；对溢出窗口 PrintWindow 能抓到含 8 个图标的面板（234×114）。
- **关键坑：接管任务栏后 UIA 树为空**：
  - 任务栏在 `ABS_AUTOHIDE` 且隐藏时，仅 `ShowWindow(SW_SHOWNOACTIVATE)` 不够：按钮数=0（即使窗口可见 600ms）。
  - 把光标移到屏幕底边也不会唤起（被置顶 Dock 覆盖，实测不可行）。
  - 解决：抓取期间临时 `ABM_SETSTATE` 清除 `ABS_AUTOHIDE` 位，`ShowWindowAsync(tray, SW_SHOWNOACTIVATE)`，等 260ms，再枚举/截取；结束后 `ShowWindowAsync(SW_HIDE)`，恢复原 AppBar state。实测清除 auto-hide + 显示后能枚举到 `buttons=33, tray=15`。

**新增 `src-tauri/src/tray.rs`**：

- 依赖：
  - `windows-sys` features 增加 `Win32_Storage_Xps`（`PrintWindow` 绑定）；`windows` crate features 增加 `Win32_UI_Accessibility`、`Win32_System_Variant`、`Win32_System_Ole`。`Win32_System_Com` 已有。
- 结构：
  - `TrayIcon { id, name, icon, hidden }`；`TraySnapshot { icons, hidden, has_overflow }`。
  - `with_uia(f)`：`CoInitializeEx(COINIT_APARTMENTTHREADED)` + `CoCreateInstance(CUIAutomation, CLSCTX_INPROC_SERVER)` + `f(&IUIAutomation)`；结束时 `CoUninitialize`。
  - `collect_buttons(uia, hwnd)`：`ElementFromHandle` → `CreateTrueCondition` → `FindAll(TreeScope_Descendants, &cond)` → 只收 `CurrentControlType == UIA_ButtonControlTypeId` 且 `CurrentClassName` 以 `SystemTray.` 开头的元素。
  - `is_expander`：aid `SystemTrayIcon` + class `SystemTray.NormalButton` + name 含“显示隐藏的图标”。
  - `is_visible_icon`：SystemTray.*，排除 `SystemTray.OmniButton`（时钟）、`SystemTray.ShowDesktopButton`、expander、name 为 “RecluseDock” 的本程序托盘图标。
  - `is_hidden_icon`：SystemTray.* 且（aid `NotifyItemIcon` 或 class `SystemTray.NormalButton`），排除 RecluseDock。
  - `capture_window(hwnd)`：`PrintWindow(hwnd, mem_dc, 2)` → `GetDIBits` → BGRA 底向上转 RGBA 顶向下 → `RgbaImage`。
  - `crop_icon`：按钮中心裁方形，边长 `min(bw,bh)-4` clamp 到 18–36px；`png_data_url` 转 `data:image/png;base64,...`。
  - **稳定 ID**：`stable_id(hidden, b, ordinal)` = `kind|automationId|class|nameHash|ordinalAmongSameName`（`kind` 为 `v` 或 `h`，nameHash 用 `DefaultHasher`）。`find_by_id(id, hidden, buttons)` 按相同规则重新定位。
    - 之前用 `v:index`，但实测托盘图标会动态增减（任务管理器图标消失导致所有 index 左移，第一次右键误报“托盘图标已变化”）；改成稳定 ID 后，在接管状态左键点击网络图标成功。
    - 仍有限制：空名称同名同 class/aid 的图标靠 ordinal 区分，若这些空白图标相对顺序变化，仍可能点错；名称变化（如输入法模式“中文/英语”、音量文本）不影响 hash 定位，因为只对当前快照的 name 做 hash；若图标工具提示文本变了，旧 ID 会找不到（返回“托盘图标已变化，请刷新”）。
  - `probe_overflow_icons(uia, expander)`：调用 expander 的 `IUIAutomationInvokePattern`，轮询 `find_overflow()`（`TopLevelWindowForOverflowXamlIsland` 或 `NotifyIconOverflowWindow`，要求可见），等 140ms，`capture_window`，`collect_buttons`，过滤 hidden，build icons，`close_overflow_if_open()`（先检查仍可见再发 Esc）。
  - `snapshot(probe_hidden, takeover)`：
    - **必须在 `taskbar::capture_taskbar(takeover, || { ... })` 闭包内先 `collect_buttons` 再截图**（最初先 collect 后 show，导致接管时 icons=0；已修）。
    - 读取当前可见图标、`has_overflow`；可选探针刷新隐藏缓存；返回 snapshot。
    - 隐藏图标缓存 `hidden_cache(): Mutex<Vec<TrayIcon>>`（OnceLock）。`probe_hidden=false` 时返回缓存（初始为空，直到第一次打开托盘面板/显式探针）。
  - `click(id, button, takeover)`：
    - 解析稳定 ID 的 `v|`/`h|` 种类；`v`：在 `capture_taskbar(takeover, ...)` 内 collect & `find_by_id`，左键 `IUIAutomationInvokePattern.Invoke()`，右键 `IUIAutomationElement3::ShowContextMenu()`。
    - `h`：在 `capture_taskbar(takeover, ...)` 内 invoke expander、等待溢出窗口、collect、`find_by_id`；左键 Invoke 后等 120ms，若溢出窗口仍可见则 Esc；右键直接 `ShowContextMenu`。
    - 错误信息会通过前端 toast 显示，例如“托盘图标已变化，请刷新后重试”“该托盘图标不支持右键菜单”。

**`taskbar.rs` 改动**：

- 新增 `static PRESENT_LOCK: Mutex<()>` 和 `capture_taskbar(takeover, f)`：
  - `PRESENT_LOCK` 串行化任务栏可见性变化；`enforce_if`、`enable_takeover`、`restore`、`force_restore_shell` 都先拿这把锁。
  - 若 `takeover && was_hidden`：记录 `original = appbar_state()` → `set_appbar_state(original & !ABS_AUTOHIDE)` → `ShowWindowAsync(tray, SW_SHOWNOACTIVATE)` → sleep 260ms → `f()` → `ShowWindowAsync(SW_HIDE)` → sleep 35ms → `set_appbar_state(original)` → 返回。
  - 否则直接 `f()`。
  - **代价**：接管模式下每次托盘抓取（前端每 7 秒轮询一次 + 打开溢出面板/点击）都会让原生任务栏在置顶 Dock 背后短暂显示约 0.3 秒，并临时改变 AppBar 状态；通常被 Dock 遮住，但透明玻璃下可能看到闪动，且可能触发最大化窗口的工作区变化。后续优化方向：只在 UIA 图标集变化或显式刷新时抓图；降低轮询频率；或研究窗口隐藏时直接从 UIA provider 取图标。
- **恢复竞态修复**（收尾时发现并修复）：
  - 背景线程每 800ms 调用 `taskbar::enforce_if(|| ...读 config.take_over_taskbar...)`，在 `PRESENT_LOCK` 内复查开关，避免“恢复”命令后又被旧读数的 tick 隐藏。
  - `restore_native_taskbar` 改为先更新 config/persist（false），再 `taskbar::restore()`。
  - 实测：启用 → 任务栏隐藏；恢复 → 任务栏立刻可见（之前出现过恢复后仍隐藏、退出才显示的现象）。

**`commands.rs` / `lib.rs`**：

- `get_tray_icons(state, probe_hidden: Option<bool>)`：读取 `take_over_taskbar`，`spawn_blocking(move || tray::snapshot(probe, takeover))`。
- `click_tray_icon(state, id, button: Option<String>)`：默认 left，`spawn_blocking(tray::click)`。
- 两个命令已注册。

**前端 `ui/app.js` / `ui/styles.css` / `index.html`**：

- `index.html` 原本已有 `<div id="tray-mirror" hidden></div>`，本轮未改 HTML。
- `S.tray = { icons, hidden, hasOverflow, loading, seq, error }`。
- `PANEL_HEIGHT.tray = 360`，`PANEL_WIDTH.tray = 420`。
- 新增函数：`trayIconMarkup(t, withLabel)`、`renderTrayMirror()`、`refreshTray(probeHidden=false)`、`renderTrayMarkup()`、`forwardTrayClick(id, button)`、`bindTrayContextMenu()`。
  - `renderTrayMirror()`：在 `#tray-mirror` 渲染可见图标（28×32 按钮、20×20 图片、`object-fit: cover`、圆角 6px）；有溢出时追加 `^` 按钮（`.tray-more`，mask `chevron-up.png`，panel 打开时 active 并旋转 180°）；无图标/禁用时 `mirror.hidden=true` 且清空。
  - `refreshTray()`：`invoke("get_tray_icons", {probeHidden})`；seq 防过期；更新状态；完成时刷新镜像与 tray panel；错误放 `S.tray.error`。
  - 托盘面板：标题“托盘图标” + 隐藏图标数；`刷新` 按钮；4 列网格，每项 74px 高、32×32 图标、10.5px 截断标签；底部说明“点击转发，右键菜单视实现而定”。
  - `forwardTrayClick`：调 `click_tray_icon`，失败 toast；随后 420ms 和 1100ms 各刷新一次（注意右键隐藏/接管时可能触发额外抓取）。
  - `bindTrayContextMenu`：document 级 `contextmenu` 捕获 `.tray-item[data-act="tray-click"]`，`preventDefault()` 后调用 `button:"right"`。
- `handleAction` 增加 `tray-overflow-toggle`（开/关托盘面板）、`tray-refresh`、`tray-click`。
- `openPanel("tray")` 会调用 `refreshTray(true)` 探测隐藏图标；托盘面板会维持打开，不受 window blur 自动关闭影响。
- **blur 修复**：`bindStage()` 的 window blur 处理原来无条件 `closePanel()`；实测接管模式下打开托盘面板后，探针/原生 flyout 会夺焦点导致 110ms 后自动关闭。改为 `if (S.panel && S.panel !== "tray") closePanel()`。修复后接管状态下托盘面板稳定保持打开并显示 8 个隐藏图标。
- `renderPanel()` 增加 `case "tray"`，并在无 panel/渲染后调用 `renderTrayMirror()` 以更新 `^` 按钮 active 状态。
- `applyConfig()`：若 `tray_mirror=false`，清空状态/镜像，若当前是 tray 面板则关闭；否则渲染镜像，若还没有图标且不在加载中则 `refreshTray(false)`。
- 设置面板新增 `toggleRow("tray_mirror", "系统托盘镜像", ...)`（此前只有后端默认 true，没有 UI 开关）。
- `boot()` 中 `bindTrayContextMenu()`、`refreshTray(false)`；每 7 秒轮询 `refreshTray(false)`（面板打开/加载中时跳过？当前条件是 `!S.tray.loading && tray_mirror`，**面板打开时仍会轮询**）。
- `window.__recluseDock` 暴露 `refreshTray` 便于测试。
- CSS：`.tray-mirror[hidden]{display:none}`；`.tray-item` 改为 28×32、加 padding；`.tray-item img` 20×20 cover 圆角 6；`.tray-fallback`；`.tray-more-glyph` mask；`.tray-grid` 4 列、`.tray-grid .tray-item` 74px 高；`.tray-label`；`.tray-empty`。

**实测证据**：

- 非接管（任务栏可见）：`get_tray_icons(probeHidden:false)` 返回 12–13 个可见图标，全部有 PNG data URL；`has_overflow=true`；`get_tray_icons(probeHidden:true)` 约 470ms 返回 8 个隐藏图标（排除了 RecluseDock 自己），每个有 PNG；打开面板 DOM 中 8 个 `.tray-grid .tray-item`，标签为 WorkBuddy、v2rayN 长名称、DeepSeek Harness、托盘图标 4、Tailscale、企业微信、网易UU远程、荣耀电脑管家；整屏截图 `_smoke/tray-panel.png` 显示面板正常。
- 非接管右键：`click_tray_icon({id: "v:11" /*当时音量*/, button:"right"})` 返回 ok，整屏截图 `_smoke/tray-rightclick.png` 显示原生音量右键菜单（“声音问题疑难解答 / 打开音量合成器 / 声音设置”）。
- 非接管左键：按当前快照找到 name 含“网络”的图标并转发左键，返回 ok，截图 `_smoke/tray-leftclick.png` 显示 Windows 网络/快速设置面板。
- 接管（`take_over_taskbar=true`）：任务栏 `IsWindowVisible=False`；修复 UIA 时序后 `get_tray_icons` 返回 12 个可见图标（全部 PNG）+ 8 个隐藏（缓存）；打开托盘面板稳定（`panel="tray"`，grid=8，innerH=435）；截图 `_smoke/takeover-tray.png` 显示原生任务栏已隐藏、Dock 右区显示镜像图标、面板显示隐藏图标；抓取后任务栏仍隐藏、journal 仍在、进程 `Responding=True`。
- 接管下稳定 ID 左键：网络图标 `id` 形如 `v|SystemTrayIcon|SystemTray.AccentButton|...`，`click_tray_icon` 返回 ok，任务栏仍隐藏、进程正常。
- 任务栏恢复竞态：修复后再次实测 `update_settings(take_over_taskbar:true)` → 隐藏；`restore_native_taskbar` → 1 秒内可见、journal 删除。

---

## 5. 已验证 / 未验证清单

### 5.1 较早的 M1 冒烟（改动图标/预览/托盘之前）

`scripts/smoke-m1.mjs` 曾 15/15 全部 PASS（2026-12-30 14:00 左右）：

- 底部栏尺寸与 110% DPI 对齐；固定项图标渲染；抽屉面板与 tile；从抽屉固定到 Dock；日历（31 天、今天、翻月、Esc）；深色主题；胶囊形态；搜索面板打开聚焦；应用搜索“记事本”；文件名搜索 `name-probe-7b1c.txt`；内容搜索 `content-probe.txt`（snippet）；Esc 关闭搜索并恢复高度；点击固定项激活/最小化与 running/foreground 圆点。

### 5.2 本轮已验证（详见第 4 节）

- HarmonyOS 图标资源实际加载与 CSS mask 生效。
- DWM 预览显示、保持、离开隐藏、点击预览切回源窗口；无死锁。
- 托盘可见/隐藏图标枚举、PNG 捕获、面板渲染、左键/右键转发（非接管）；接管下可见图标抓取、隐藏面板稳定、稳定 ID 左键；接管下恢复竞态修复。
- 退出时任务栏恢复；当前进程已不在运行，任务栏可见，journal 不存在，配置干净。

### 5.3 尚未验证 / 未重跑

- **`smoke-m1.mjs` 在图标、DWM 预览、托盘改动后尚未重跑**；先重跑并修回归。
- Rust 单测（`cargo test --lib`）本轮没有跑；预计仍应通过 4 个测试（图标探测、搜索根/内容匹配、skip 列表、UTF-16 解码），但新模块没有专门测试。
- 托盘隐藏图标（面板内）左键/右键在非接管与接管下均未逐一点击实测；特别是接管下右键隐藏图标，`capture_taskbar` 在 `ShowContextMenu()` 后马上隐藏任务栏，菜单可能被关闭；需要验证/修。
- 接管下可见托盘图标右键：同样因为 `capture_taskbar` 会立刻隐藏任务栏，原生上下文菜单是否保留未知（非接管下已实测 ok）。若要修：右键时让任务栏在菜单打开期间保持显示，或改为在 Dock 内自绘菜单/其他转发方式。
- 接管下点击可见图标：`capture_taskbar` 会临时显示任务栏、Invoke、再隐藏；实测网络左键 ok，但不同应用的托盘图标（尤其有弹出菜单/本身是 XAML flyout）需逐一验证。
- 托盘每 7 秒抓取在接管下的视觉闪烁/工作区抖动未做主观评估；性能/CPU 未测。
- 多显示器托盘、多显示器任务栏接管未做。
- 开始按钮实机唤起原生开始菜单未在自动化中验证；此前只验证了 `open_start` 命令存在和发送 Win 键逻辑。
- 自启动注册表写入后的实际重启登录未验证。
- 拖拽文件添加、Store 应用（`shell:AppsFolder`）实际启动、`.lnk` 解析真实路径、中文 IME 搜索选词均未本轮重测。
- 形态 B、控制中心真实能力、通知中心完全未做。

---

## 6. 关键工程约束 / 设计事实

1. **前端资源嵌入**：`tauri.conf.json` 的 `frontendDist: "../ui"`，构建时资源会被嵌入 exe；改完 `ui/` 后必须 `cargo build --features tauri/custom-protocol` 才能看到页面变化（开发时也如此，没有 `dev:web` 热更新）。
2. **DPI**：本机物理 2560×1440、work_bottom=1392、`devicePixelRatio=1.1`，而 Tauri `scale_factor()`/`GetDpiForWindow()` 可能返回 1.0；所以前端把 `devicePixelRatio` 传给 `set_surface(..., scale)`，后端据此计算物理尺寸/位置；托盘/预览也用同一 scale。
3. **窗口模式**：Dock 窗口 `WS_EX_NOACTIVATE`；只有搜索输入时 `begin_interaction()` 临时激活并记录上一个外部窗口，`end_interaction()` 在仍拥有前台时恢复。预览宿主和托盘 UIA 操作不要干扰这个流程（托盘面板 blur 已例外处理）。
4. **面板**：单窗口内向上/向下扩展。`PANEL_HEIGHT/WIDTH` 固定：search 430/700、drawer 560/940、calendar 470/372、settings 650/680、control 430/640、**tray 360/420**。`applyFit` 根据 `#bar` 宽度/面板宽度设置 `set_surface`；全宽时宽度=显示器逻辑宽，胶囊时按内容宽度。
5. **搜索**：应用索引后台 warm-up（PowerShell `Get-StartApps` + 开始菜单扫描）；文件搜索 `spawn_file_search` 按根目录线程并发 + mpsc 聚合 + 批量 `search-progress` 事件；`MAX_RESULTS=80`、`MAX_CONTENT_BYTES=512KB`、`SEARCH_TIME_LIMIT=12s`；默认 roots = Desktop/Documents/Downloads（额外 roots 优先）；跳过 appdata 自身目录、系统大目录、node_modules/.git/target 等；无 PDF/docx 解析。
6. **任务栏接管**：`ABS_AUTOHIDE` + 隐藏 `Shell_TrayWnd`/`Shell_SecondaryTrayWnd`；journal 记录 `original_state`；后台 800ms enforce，`system_menu_open()`（StartMenuExperienceHost/SearchHost/SearchApp/ShellExperienceHost/TextInputHost 在前台）时跳过，避免打断原生开始菜单/搜索。**只操控主显示器任务栏**。`--restore-shell` 可跨进程强制恢复。
7. **锁顺序**：`taskbar` 的 `PRESENT_LOCK` 保护任务栏可见性；`enforce_if` 在锁内读 config（PRESENT_LOCK → config lock）。`update_settings` 先释放 config lock 再调 `taskbar::enable_takeover/restore`；不要在持有 config lock 时调 `capture_taskbar`（保持锁顺序）；预览的 `PreviewCtl` 锁与任务栏锁独立。
8. **API 参数**：Tauri 命令 JS 用 camelCase，Rust 用 snake_case（`anchorX` → `anchor_x`、`requestId` → `request_id`、`probeHidden` → `probe_hidden`、`itemLeft` → `item_left` 等）。
9. **工具环境坑**：
   - 构建/运行 cargo 前清 `$env:DOTNET_STARTUP_HOOKS = $null`（旧 .NET 工具链相关）。
   - PowerShell 无 `rg`；用 `grep`/`glob`/`read` 工具或 PowerShell 原生命令。
   - 复杂 CDP 表达式不要直接在 PowerShell 参数里拼；写 `.mjs` 文件运行，避免 `await`/引号/反斜杠被拆参数（曾出现 `http://127.0.0.1:await/json` 的测试脚本错误）。
   - `Stop-Process -Force` 会跳过退出恢复逻辑；若此时 `take_over_taskbar=true`，任务栏会保持隐藏 + journal 残留；下次启动会自动恢复/重新接管，或用 `--restore-shell`。正常测试结束务必用 `quit_app`/`restore_native_taskbar`。
   - 开发配置与测试数据：`_smoke/`（探针文件、截图）、根目录 `build.log/check.log/dock-out.log/dock-err.log`、`scripts/cdp-*.mjs`、`scripts/smoke-m1.mjs`、`scripts/icon-contact-sheet.py` 都在；发布前应清理或移到测试目录。

---

## 7. 已知限制与风险（按重要性）

### 7.1 托盘镜像

- 接管时每次抓取会临时显示任务栏、清 `ABS_AUTOHIDE` 约 300ms；UI 闪烁/工作区影响未优化；前端 7 秒轮询会反复触发。
- 接管下右键（可见/隐藏）菜单可能因 `capture_taskbar` 立即隐藏任务栏而消失；非接管右键已实测成功。
- 隐藏图标左键点击在接管下未实测；非接管下也未逐个验证。
- 抓到的图标是“任务栏/flyout 背景方形截图”缩小到 20×20，带圆角 6px，视觉上不像 HarmonyOS 单色 glyph，且 12–13 个图标占据右侧较多宽度；系统输入指示会出现两个（中文模式/简体中文），“空白名称”图标用“托盘图标 N”命名。
- 只抓主任务栏 `Shell_TrayWnd`，未处理副屏托盘。
- 截图裁剪尺寸假设了 110% 缩放/按钮尺寸；其他 DPI 下可能裁到图标边缘（side 18–36 clamp）。
- UIA 依赖 Windows 11 XAML 任务栏；不同 Windows 11 版本/Explorer 实现的 class/aid 可能有差异。
- UIA `ShowContextMenu()` 对部分遗留托盘图标（非 XAML/第三方实现）可能失败；失败会 toast，不会自动降级到物理右键。
- 隐藏图标缓存不会自动过期，只有打开托盘面板/点刷新时探测；应用退出后隐藏图标变化需重新探测。
- 稳定 ID 使用名称 hash；系统图标名称随状态变化（如音量百分比、网络状态）时旧快照 id 失效，点击会提示“托盘图标已变化，请刷新后重试”；目前成功路径是点击前拿最新快照。

### 7.2 DWM 预览

- 只选第一个未最小化窗口；同应用多窗口不能选择；最小化时无预览。
- 只对 `entry.exe` 可匹配的固定应用生效（`.lnk` 已解析 exe、exe 直接取路径；Store 应用无 exe 不生效）。
- 预览在屏幕边缘会 clamp；顶部模式会尝试在栏下方显示但未验证。
- 预览卡片深色、固定 360×250、GDI 标题单行省略；无圆角阴影精修（用 DWM 圆角 + region）。
- 预览宿主线程/窗口未在退出时显式销毁（进程退出自动回收）；`hide_force` 在退出时被调用。

### 7.3 任务栏接管

- 仅主显示器；会改 AppBar 状态，仍有系统级风险；`system_menu_open` 名单外的系统 flyout 可能被 enforce 打断。
- 抓取托盘的短暂显示逻辑与接管状态耦合；`capture_taskbar` 在 `PRESENT_LOCK` 内 sleep（260ms），期间 `enforce` 等锁。
- 非正常终止：journal 存在时重启会根据 `config.take_over_taskbar` 重新接管或恢复；不要手动删除 journal 而不恢复状态。

### 7.4 其他功能缺口

- 形态 B 未实现，`mode:"b"` 禁用；`update_settings` 若被外部写入 `mode:"b"` 会把 Dock 移到底部/顶部但无 topbar。
- 通知中心未实现（无 WinRT UserNotificationListener）。
- 控制中心仅占位。
- `show_labels`（Dock 图标下标签）、`auto_hide`（自动隐藏）、`hide_in_fullscreen`（全屏隐藏）后端有字段/设置可能未接 UI 逻辑：检查 `app.js` 是否暴露 `show_labels` 开关；本轮搜索只看到 `hover_preview`/`hover_zoom`；`hide_in_fullscreen`、`auto_hide` 均无实际逻辑。
- `bar_form` 胶囊时背景/圆角/位置已验证到宽度；胶囊下预览锚点/托盘面板显示尚未专门验证。
- 图标素材版权/许可：仅原型阶段使用，发布/分发前需替换为官方授权资源或自绘；`icons/` 中其余图标未接入。
- 版本 0.1.0，debug 构建；无安装器/自动更新/崩溃日志/遥测。

---

## 8. 下一步任务清单（建议给接手 Agent 的顺序）

### P0：先稳定当前状态，不急着加新模块

1. **重新构建并重跑冒烟**
   - `cargo build --features tauri/custom-protocol`
   - 启动带 CDP，运行 `node scripts/smoke-m1.mjs`；验证 15 项在图标/预览/托盘改动后仍通过。
   - 运行 `cargo test --lib`（清 `DOTNET_STARTUP_HOOKS`）。
   - 注意 smoke 会写 pinned/drawer/search_roots，结束时检查并重置配置。
2. **补托盘验证/修复**
   - 验收隐藏图标左键/右键（非接管 + 接管），尤其接管下 `ShowContextMenu` 是否被 taskbar hide 关闭。
   - 验收接管下可见图标右键。
   - 评估并降低 7 秒轮询的宿主显示闪烁；至少让 `refreshTray` 在 tray panel 打开或 takeover 时使用更长间隔，或按 UIA 快照变化触发。
   - 可选：在 `tray_mirror` 盘里过滤掉重复的输入法指示/系统状态图标，或让用户配置。
   - 补充 Rust 单测：稳定 ID 解析、按钮分类（纯函数拆分）、capture_taskbar 的 AppBar 状态恢复不易测，至少做手动测试脚本。
3. **清理与工程化基线**
   - 删除根目录 `build.log`、`check.log`、`dock-err.log`、`dock-out.log`；`_smoke/` 移到测试目录或清理（测试脚本不依赖截图，仅 `_smoke/content-probe.txt`、`_smoke/name-probe-7b1c.txt` 被单测/冒烟用）。
   - 清理 `win32.rs` 的 12 个 warnings（先确认哪些函数可删，如 `foreground_class`/`window_title`/`exe_for_window`/`open_folder`/`open_url`/`last_error_string` 等），保留 `is_minimized`（已被 preview 使用）。
   - 写 README：运行/构建、数据目录、功能、已知限制、图标版权声明；本 HANDOFF.md 可作为底稿。
   - `git init` + `.gitignore`（node_modules/target/gen/dist/*.log/_smoke）并做基线提交。
   - 可选：`npx tauri build --no-bundle` 产出 release（当前 bundle.active=false）。

### P1：核心大功能（按用户原要求）

4. **形态 B 顶部栏 + 通知中心**
   - 需第二窗口（label `topbar`，透明、无边框、置顶、skipTaskbar、NOACTIVATE）；加载 `index.html?surface=topbar` 或在 JS `boot()` 按 `location.search` 渲染 topbar。
   - 左：通知中心入口（无未读红点）；右：时间日期 + 托盘镜像 + 控制中心；底部 Dock 仍保留开始/搜索/中区，但右区移空；`mode:"b"` 时启用 topbar、底部 `set_surface(anchor="bottom")`，并让 `set_surface` 支持目标窗口/窗口尺寸独立定位。
   - 通知中心：`UserNotificationListener`（WinRT）或降级 PowerShell bridge；权限引导、分组列表、清空、点击打开；**无未读徽标**。
   - `tauri.conf.json` 增加 topbar 窗口或运行时 `WebviewWindowBuilder`；事件（`config-changed`、`tray-action` 等）会广播到两个窗口，需让 topbar JS 也响应。
5. **控制中心真实能力**
   - Core Audio：`IAudioEndpointVolume` 音量/静音、输入输出设备枚举/切换；麦克风静音（Capture endpoint）；可参考旧 RecluseBoard `AudioCore.cs`（纯 COM）但不要依赖其代码直接拷贝。
   - Wi‑Fi：wlanapi（已有 windows-sys feature），扫描/连接/断开；蓝牙：WinRT Radio/Bluetooth 或 PowerShell bridge。
   - 电池已有真实数据；前端控制中心目前只有占位卡片，需要重写。
6. **设置补齐**
   - `show_labels`、`auto_hide`、`hide_in_fullscreen`：修 UI + 后端逻辑。
   - 设置里 `mode:"b"` 目前禁用；实现后启用。`tray_mirror`/`hover_preview` 已加开关。
   - 验证 `search_roots` 添加/移除、`clock_seconds`、`show_running_dot` 等前后端联通。
7. **搜索增强**
   - Store 应用启动验证（`explorer.exe "shell:AppsFolder\..."`）；`.lnk` 匹配；应用图标 fallback；文件搜索排除项优化；可选 Office/PDF 内容解析（后需求）。
8. **托盘镜像精修**
   - 降低抓取闪烁/后台显示；右键在接管下的可靠性；隐藏图标逐个测试；多显示器支持（或明确限制）。

### P2：发布

9. Release 构建、安装/卸载脚本、自动更新（可选）、README/许可、Git 标签。

---

## 9. 关键文件索引

| 文件 | 说明 |
|---|---|
| [src-tauri/src/lib.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/lib.rs) | Tauri builder、模块注册、invoke_handler、托盘菜单、单实例、enforce 线程 |
| [src-tauri/src/commands.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/commands.rs) | 所有 Tauri 命令：状态、窗口布局、图标、搜索、入口、设置、预览、托盘、任务栏恢复、退出 |
| [src-tauri/src/config.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/config.rs) | Settings/Entry/Config、默认值、持久化、数据目录 |
| [src-tauri/src/win32.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/win32.rs) | windows-sys FFI：窗口枚举/激活/图标提取/开始菜单/监视器/电池/.lnk 解析 |
| [src-tauri/src/taskbar.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/taskbar.rs) | 任务栏接管/恢复、journal、`PRESENT_LOCK`、`capture_taskbar`、`enforce_if` |
| [src-tauri/src/tray.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/tray.rs) | **本轮新增**：UIA 托盘枚举、PrintWindow 抓图、稳定 ID、溢出探测、点击转发 |
| [src-tauri/src/preview.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/preview.rs) | **本轮新增**：DWM 预览宿主线程、缩略图注册、GDI 标题、hover 定时器、点击激活 |
| [src-tauri/src/search.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/search.rs) | 应用索引、文件/内容搜索、事件流、单测 |
| [src-tauri/Cargo.toml](D:/A-Zhao/Recluse/RecluseDock/src-tauri/Cargo.toml) | 依赖与 features（含本轮新增的 Xps/Accessibility/Variant/Ole） |
| [ui/app.js](D:/A-Zhao/Recluse/RecluseDock/ui/app.js) | 全部前端逻辑（图标、布局、搜索、抽屉、日历、设置、预览、托盘） |
| [ui/styles.css](D:/A-Zhao/Recluse/RecluseDock/ui/styles.css) | 玻璃风格 UI、mask 图标、托盘/预览相关样式 |
| [ui/index.html](D:/A-Zhao/Recluse/RecluseDock/ui/index.html) | 页面骨架（#stage/#panel/#bar/#dock/#tray-mirror/#clock-btn/#control-btn） |
| [ui/assets/harmony/](D:/A-Zhao/Recluse/RecluseDock/ui/assets/harmony) | 已复制的 11 个 HarmonyOS 图标资源 |
| [scripts/cdp-eval.mjs](D:/A-Zhao/Recluse/RecluseDock/scripts/cdp-eval.mjs) | CDP 执行 JS |
| [scripts/cdp-shot.mjs](D:/A-Zhao/Recluse/RecluseDock/scripts/cdp-shot.mjs) | **本轮新增**：CDP 截图 |
| [scripts/smoke-m1.mjs](D:/A-Zhao/Recluse/RecluseDock/scripts/smoke-m1.mjs) | M1 15 项冒烟 |
| [scripts/icon-contact-sheet.py](D:/A-Zhao/Recluse/RecluseDock/scripts/icon-contact-sheet.py) | **本轮新增**：生成图标总览图（用 bundled Python 的 PIL） |
| [_smoke/](D:/A-Zhao/Recluse/RecluseDock/_smoke) | 测试探针、截图、图标总览；发布前清理 |
| `%LOCALAPPDATA%\RecluseDock\Harmony` | 运行时配置/备份/接管日志（当前干净） |

---

## 10. 当前干净状态（交接时点核对）

- `reclusedock` 进程：**不存在**。
- 原生任务栏：**可见**。
- `taskbar-takeover.json`：**不存在**。
- `config.json`：`mode:"a"`、`bar_form:"full"`、`theme:"light"`、`take_over_taskbar:false`、`pinned:[]`、`drawer:[]`、`search_roots:[]`、`hover_preview:true`、`tray_mirror:true`（完整内容见 1.3）。
- 最后启动的进程 PID 10368 已通过 `quit_app` 正常退出（退出时任务栏恢复）。
- 原 `%LOCALAPPDATA%\RecluseDock\` 下旧 RecluseBoard 文件未改动。

---

## 11. 复用的测试命令 / 片段

### 启动并检查托盘

```powershell
$exe = Resolve-Path .\src-tauri\target\debug\reclusedock.exe
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9222'
Start-Process -FilePath $exe -WorkingDirectory (Split-Path $exe) -PassThru `
  -RedirectStandardError 'D:\A-Zhao\Recluse\RecluseDock\dock-err.log' `
  -RedirectStandardOutput 'D:\A-Zhao\Recluse\RecluseDock\dock-out.log' -WindowStyle Hidden
Start-Sleep -Seconds 7
node .\scripts\cdp-eval.mjs "(async()=>{ await new Promise(r=>setTimeout(r,1500)); const s=window.__recluseDock.state(); return JSON.stringify({takeover:s.config.settings.take_over_taskbar, icons:s.tray.icons.length, hidden:s.tray.hidden.length, overflow:s.tray.hasOverflow, err:s.tray.error}); })()"
```

### 打开托盘面板并验证隐藏图标

```powershell
node .\scripts\cdp-eval.mjs "(async()=>{ await window.__recluseDock.openPanel('tray'); await new Promise(r=>setTimeout(r,1500)); const s=window.__recluseDock.state(); return JSON.stringify({panel:s.panel, hidden:s.tray.hidden.length, grid:document.querySelectorAll('.tray-grid .tray-item').length}); })()"
```

### 任务栏接管/恢复 + 核对

```powershell
# 启用
node .\scripts\cdp-eval.mjs "window.__TAURI__.core.invoke('update_settings',{patch:{take_over_taskbar:true}}).then(c=>JSON.stringify({takeover:c.settings.take_over_taskbar}))"
# 恢复（推荐，会先落盘再恢复，避免 enforce 竞态）
node .\scripts\cdp-eval.mjs "(async()=>{ const c=await window.__TAURI__.core.invoke('restore_native_taskbar'); await new Promise(r=>setTimeout(r,1000)); return JSON.stringify({takeover:c.settings.take_over_taskbar}); })()"
# 进程/任务栏检查
Get-Process reclusedock -ErrorAction SilentlyContinue | Select-Object Id,Responding
Get-ChildItem (Join-Path $env:LOCALAPPDATA 'RecluseDock\Harmony') | Select-Object Name,Length
```

### 重置开发配置（可直接在页面内调用）

```js
(async () => {
  const inv = window.__TAURI__.core.invoke;
  await window.__recluseDock.closePanel().catch(() => {});
  const st = await inv("get_shell_state");
  for (const e of st.config.pinned) await inv("remove_entry", { target: "pinned", id: e.id });
  for (const e of st.config.drawer) await inv("remove_entry", { target: "drawer", id: e.id });
  await inv("restore_native_taskbar");
  await inv("update_settings", { patch: {
    search_roots: [], mode: "a", bar_form: "full", theme: "light",
    hover_preview: true, hover_zoom: true, show_running_dot: true,
    clock_seconds: false, tray_mirror: true, take_over_taskbar: false
  }});
})()
```

### 安全退出（会恢复任务栏并删 journal）

```powershell
node .\scripts\cdp-eval.mjs "window.__TAURI__.core.invoke('quit_app'); 'quit-sent'"
```

---

## 12. 交接检查清单（下一位 Agent 开始前）

- [ ] 读完本文件第 0、4、7、8 节。
- [ ] 检查 `Get-Process reclusedock` 无进程、任务栏可见、`taskbar-takeover.json` 不存在、`config.json` 为干净状态。
- [ ] 按第 8 节 P0 第 1 条先跑构建 + `cargo test --lib` + `smoke-m1.mjs`，再继续新功能。
- [ ] 不要同时展开形态 B、控制中心、通知中心三大块；优先先补完托盘/预览验证与工程化，再按路线图推进。
- [ ] 用户希望暂停时用 `update_goal(action:"pause")`；`resume` 只能由用户触发。

---

*本文件由开发过程中的自动化记录与实测结果整理；所有“已验证”均指 2026-12-30 在 `D:\A-Zhao\Recluse\RecluseDock` 当前工作区/当前 Windows 11 机器上的结果。未标已验证的部分请以重新测试为准。*
