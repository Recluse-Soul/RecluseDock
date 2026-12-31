# RecluseDock 开发交接文档

> 交接时间：2026-12-31 09:50（Asia/Shanghai）  
> 项目目录：`D:\A-Zhao\Recluse\RecluseDock`  
> 目标 ID：`goal-2360683a-bb43-409f-9874-1fc4019f1257`（已按用户要求暂停，phase = paused，revision 8）  
> 本节点：**P0 与 P1 全部完成；P2 发布准备已完成并推送 v0.1.0 标签；新增 Office Open XML 与 PDF 正文搜索、搜索结果应用固定到 Dock、Store 应用运行状态与切换。**

---

## 0. 给接手的 Agent 的 30 秒摘要

1. 项目是 **Rust + Tauri 2 + WebView2** 的 Windows 11 仿 HarmonyOS Dock，代码全部在 `D:\A-Zhao\Recluse\RecluseDock`；已有 git 仓库与 README，Release 可执行文件与安装/卸载脚本已就绪（未生成 MSI/NSIS 安装包，未实现自动更新）。
2. 可执行文件：
   - 调试构建：[debug/reclusedock.exe](D:/A-Zhao/Recluse/RecluseDock/src-tauri/target/debug/reclusedock.exe)
   - 发布构建：[release/reclusedock.exe](D:/A-Zhao/Recluse/RecluseDock/src-tauri/target/release/reclusedock.exe)（约 11.5 MB，前端资源已嵌入；改 `ui/` 后必须重新构建）。
3. 应用当前**未运行**；原生 Windows 任务栏**已恢复可见**；接管日志已删除；用户配置已重置为首次运行状态（见第 10 节）。
4. 已实现并验证：底部栏与胶囊形态、开始按钮唤起原生开始菜单、自绘搜索（应用/文件名/文本内容）、九宫格抽屉、固定项启动/切换/最小化/运行圆点、日历、深浅主题、**DWM 实时悬停预览**、**Windows 11 托盘镜像（可见图标 + 溢出区 + 左键/右键转发）**、**形态 B 顶部栏 + 通知中心（WinRT UserNotificationListener）**、**控制中心真实能力（Core Audio 音量/静音/麦克风/音频输入输出切换、WLAN API Wi‑Fi 扫描/连接/断开、WinRT 蓝牙开关与已配对设备）**、**设置补齐（图标名称标签、自动隐藏、全屏时隐藏，以及 `search_roots`/`clock_seconds`/`show_running_dot` 联通）**、**搜索增强（Store 应用启动与图标提取、`.lnk`/AUMID 别名匹配、文件搜索排除优化）**、任务栏接管与恢复、自启动注册、托盘菜单、单实例。
5. P1 已全部完成；后续可选/遗留：通知中心清空按钮与权限拒绝场景未实测；Wi‑Fi 新网络密码连接与蓝牙开关未做破坏性实测；旧版二进制 Office（doc/xls/ppt）内容解析未实现；多显示器托盘不镜像（仅主屏，副屏任务栏保持可见）。
6. 工程化基线已完成：README、git 基线提交（`c6b0b89`）、`cargo build` 0 warning、`cargo test --lib` 4/4、`smoke-m1.mjs` 15/15。后续优先级见第 8 节。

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
  - 右：**Windows 通知区域真实图标镜像（含溢出区）**、时间日期（点击弹出时间+日历）、控制中心（真实系统能力：音量/静音/麦克风、音频输入输出切换、Wi‑Fi 扫描/连接/断开、蓝牙开关与已配对设备、电池）。
- 形态 B（顶部置顶）：顶部左侧通知中心入口、右侧时间/状态（托盘镜像）/控制中心；底部保留开始/搜索与 Dock；**无小艺助手**；通知中心入口保留但**不显示未读徽标/红点**。**已实现**：独立 `topbar` 窗口（NOACTIVATE、置顶、透明无边框、skipTaskbar），复用同一 `index.html`/`app.js`，按窗口 label 识别 surface；通知中心走 WinRT `UserNotificationListener`。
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
| 自绘搜索 | ✅ | 应用索引（开始菜单扫描 + `Get-StartApps` 补 Win11 商店应用）、`.lnk` 目标与 AUMID 别名匹配、Store 应用图标 PIDL 提取与 `.lnk` 目标图标回退、文件名/文本内容搜索、隐藏/系统目录与二进制扩展跳过；流式事件、取消、↑↓/Enter/Esc、IME 组合态 |
| 文件内容搜索 | ✅（有边界） | 按根目录并发扫描；文本前 512KB；文件 <2MB；UTF-8/UTF-16LE BOM；**默认仅 Desktop/Documents/Downloads**，可在设置里添加额外目录 |
| 九宫格抽屉 | ✅ 主流程已验证 | 添加、固定到 Dock、从抽屉固定/移除、拖拽排序、拖到 Dock 固定；空态 UI 已改为 HarmonyOS 应用中心图标 |
| Dock 固定项 | ✅ 主流程 | 图标提取、启动/激活/最小化、运行/前台圆点、拖拽排序、`.lnk` 解析 exe；Store 应用 `shell:AppsFolder` 启动已实测（计算器），`click_entry` 也支持 shell 应用路径 |
| 悬停放大 | ✅ | `hover_zoom` 已接入 CSS 变量 `--hover-scale` |
| **DWM 实时预览** | ✅ 本轮完成 | 原生宿主窗口 + `DwmRegisterThumbnail`；300ms 延迟；保持/自动隐藏；点击激活源窗口；设置项已补 |
| **系统托盘镜像** | ✅ 已精修（仅主屏） | UIA 枚举可见/隐藏托盘图标，PrintWindow 截真实像素，溢出区稳定等待与重试，左键/右键转发（接管/非接管均等待菜单关闭后收尾），轮询节流；详见第 4、7 节 |
| 时间与日历 | ✅ | 每秒时钟、月历、今天高亮、翻月、Esc 关闭 |
| 控制中心 | ✅ | 新 `audio.rs`/`wifi.rs`/`bluetooth.rs`：Core Audio 音量/静音、麦克风静音、输出/输入设备列表与默认切换（IPolicyConfig）；WLAN API Wi‑Fi 状态/扫描/连接（保存的配置或输入密码）/断开；WinRT 蓝牙开关与已配对设备列表；电池真实数据保留；前端控制中心面板已重写 |
| 形态 B 顶部栏 | ✅ | 第二窗口 `topbar`（`tauri.conf.json` + `capabilities/default.json` 放行）；顶部左铃铛、右托盘镜像/时间/控制中心；底部 Dock 右区隐藏；设置里形态 A/B 可切换；`mode:"b"` 重启后保持 |
| 通知中心 | ✅ | `notifications.rs`：WinRT `UserNotificationListener` 权限检测/申请、`Visual().Bindings()` 提取标题正文、按应用分组、点击打开（`IApplicationActivationManager` → `shell:AppsFolder` 降级）、清空；无未读红点；权限被拒/不可用时有引导 UI |
| 任务栏接管 | ✅ 主流程已验证 | 记录 AppBar 原状态、设 ABS_AUTOHIDE、隐藏任务栏窗口；异常强杀后重启自愈；正常退出/恢复按钮还原；**仅主显示器** |
| 自启动 | 🟡 已写 | `HKCU\...\Run` 写 `"exe" --startup`；尚未找机会重启验证 |
| 系统托盘菜单/单实例 | ✅ | 显示隐藏、搜索、抽屉、设置、恢复任务栏、退出；再次启动会显示 Dock |
| 设置面板 | ✅ 补齐 | 栏形态、形态 A/B、主题、图标大小、显示应用名称、悬停放大、悬停实时预览、托盘镜像、运行指示、时钟秒、自动隐藏 Dock、全屏时隐藏、文件/内容搜索、搜索范围、任务栏接管、开机自启、恢复任务栏、退出；日期/版本/退出卡片 |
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

### 4.4 形态 B 顶部栏 + 通知中心（P1 第 1 项，约 17:00–17:25）

**窗口与定位**
- `tauri.conf.json` 新增第二窗口 `topbar`：透明、无边框、置顶、skipTaskbar、visible/focus=false，加载 `index.html`（与 dock 同页）。
- `capabilities/default.json` 的 `windows` 加入 `topbar`；否则 `event.listen` 被拒（`event.listen not allowed on window "topbar"`），`config-changed` 等事件收不到。
- `lib.rs`：`initial_layout` 让底部 Dock 始终贴底（形态 B 也是底部）；新增 `initial_topbar_layout`（全宽、顶部、44 逻辑高）；setup 中给 topbar 设 `WS_EX_NOACTIVATE`，仅 `mode=="b"` 时显示；`set_topbar_visible` 供 `update_settings` 在模式切换时显示/隐藏；托盘菜单“显示/隐藏 Dock”与单实例唤起同时控制两个窗口。
- 前端 `IS_TOPBAR` 通过 `window.__TAURI__.window.getCurrentWindow().label`（`?surface=topbar` 兜底）识别；`buildTopbarSurface()` 复用 `#bar/#panel/#tray-mirror/#clock-btn/#control-btn` id 重建顶部 DOM，面板/托盘/时钟逻辑无需分叉。
- `applyFit`：Dock 永远 `anchor:"bottom"`；topbar 永远 `anchor:"top"`，高度 `TOPBAR_H(44) + 10 + panelHeight`；`set_surface` 按调用窗口 hwnd 定位，无需改签名。
- 形态 B 时 Dock 右区 `display:none`；托盘镜像/7 秒轮询只在 `trayOwner()` 为真的窗口运行（形态 A=Dock，形态 B=topbar），避免双窗口重复 UIA 抓取；切换模式时另一窗口清空托盘快照并关闭右区面板。

**通知中心**
- 新增 `src-tauri/src/notifications.rs`：
  - `snapshot(request_access)`：`UserNotificationListener::Current()` → `GetAccessStatus` → 未指定且 `request_access` 时 `RequestAccessAsync().join()`；允许时 `GetNotificationsAsync(NotificationKinds::Toast)`；`AppInfo()` 取 `AppUserModelId`/`DisplayName`；正文通过 `Notification().Visual().Bindings()` 的 `GetTextElements()` 提取（**注意**：`UserNotification.Notification()` 不是 `ToastNotification`，cast 会 `E_NOINTERFACE`，不能用 `Content()` XML）；`CreationTime` 100ns ticks 转 Unix 秒。
  - `clear()`：`ClearNotifications()` 后返回新快照。
  - `activate(app_id)`：先判断本地路径/`{GUID}\C:\...exe`，再 `IApplicationActivationManager::ActivateApplication`，失败降级 `explorer.exe shell:AppsFolder\<AUMID>`。
  - 阻塞调用都在 `spawn_blocking` 中并 `RoInitialize(RO_INIT_MULTITHREADED)`/`RoUninitialize`。
- 命令：`get_notifications(request_access?)`、`clear_notifications()`、`activate_notification(app_id)`；`Cargo.toml` windows crate 增加 `Foundation`/`ApplicationModel`/`UI_Notifications`/`UI_Notifications_Management`/`Win32_System_WinRT`。
- 前端：`S.notif` 状态；`openPanel("notifications")` 首次打开自动申请权限；面板支持权限引导（拒绝/不可用显示“打开通知设置”+重试）、空态、按应用分组列表、相对时间、刷新、清空、点击条目激活来源应用；面板打开时 5 秒轮询；铃铛入口无任何未读徽标/红点。
- 设置面板“形态”组启用形态 A/B 切换（`data-act="set-setting" data-key="mode"`）。
- `scripts/cdp-eval.mjs`、`scripts/cdp-shot.mjs` 支持 `CDP_TARGET`（按页面标题精确/包含匹配）；`smoke-m1.mjs` 优先选择标题为 `RecluseDock` 的 dock 页面。

**验证（2026-12-30 17:10–17:25）**
- `cargo build --features tauri/custom-protocol` 成功（0 warning）；`cargo test --lib` 4/4；`smoke-m1.mjs` 15/15。
- 本机 `get_notifications({requestAccess:false})` 返回 `status:"allowed"`、11 条真实通知、3 个应用分组（DeepSeek Harness / Nextcloud Talk / Microsoft Edge），标题正文正确；整屏截图确认顶部栏左侧铃铛、右侧托盘图标/时钟/控制中心、通知面板左对齐、底部 Dock 右区为空。
- 模式切换：`update_settings({mode:"b"})` 后 topbar 可见 `(0,0)-(2560,48)`、Dock 贴底 `(0,1322)-(2560,1392)`；切回 `mode:"a"` 后 topbar 隐藏、Dock 右区恢复并显示 12 个托盘图标；重启后保持 mode b；topbar 日历/控制中心面板右对齐、通知面板左对齐、高度随面板变化。
- 点击打开：用 `activate_notification("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App")` 实测成功启动 CalculatorApp（随后关闭）；未点击用户真实通知条目以免打扰。
- **未实测**：`clear_notifications` 会清空用户真实通知中心，未执行；权限 denied/unspecified 引导 UI 未在真实拒绝场景验证。

### 4.5 控制中心真实能力（P1 第 5 项，约 17:30–18:10）

**新增模块**
- `src-tauri/src/audio.rs`：Core Audio（`Win32_Media_Audio` / `Win32_Media_Audio_Endpoints`）
  - `state()`：枚举 active 输出/输入端点，读取默认设备名称、音量（0–100）、静音、麦克风静音；设备名通过 `IPropertyStore` + `PKEY_Device_FriendlyName` 读取。
  - `set_volume` / `set_muted` / `set_input_muted`：`IAudioEndpointVolume`。
  - `set_default_device(id, "output"|"input")`：先用 `IPolicyConfig`（手写 `#[windows::core::interface]`，CLSID `870af99c-171d-4f9e-af0d-e63df40c2bc9`）调用 `SetDefaultEndpoint` 切换 console/multimedia/communications 三个角色；需直接依赖 `windows-core = "0.62"`。
- `src-tauri/src/wifi.rs`：原生 WLAN API（windows-sys 需新增 `Win32_NetworkManagement_Ndis`）
  - `state()` 读取接口、当前连接与缓存网络列表；`scan()` 调 `WlanScan` 后等待 1.8s；`connect(ssid, password?)` 保存配置（开放或 WPA2PSK/AES，WPA3 用 WPA3SAE/AES）后 `WlanConnect` 并轮询最多 6s；`disconnect()` 调 `WlanDisconnect`。
  - 安全标签由 `dot11DefaultAuthAlgorithm/CipherAlgorithm` 推断；网络按 SSID 去重（优先已连接/已保存/信号强）。
- `src-tauri/src/bluetooth.rs`：WinRT `Radio`（开关与状态）+ `BluetoothDevice.GetDeviceSelectorFromPairingState(true)` + `DeviceInformation.FindAllAsyncAqsFilter` + `BluetoothDevice.FromIdAsync` 读取已配对设备及连接状态。
- `Cargo.toml` windows crate 新增 `Foundation_Collections`/`Devices_Bluetooth`/`Devices_Enumeration`/`Devices_Radios`/`Win32_Media_Audio`/`Win32_Media_Audio_Endpoints`/`Win32_Devices_FunctionDiscovery`/`Win32_UI_Shell_PropertiesSystem`/`Win32_System_Com_StructuredStorage`。
- `commands.rs` 新增命令：`get_audio_state`、`set_volume`、`set_muted`、`set_input_muted`、`set_default_audio_device`、`get_wifi_state`、`scan_wifi`、`connect_wifi`、`disconnect_wifi`、`get_bluetooth_state`、`set_bluetooth_enabled`；均在 `spawn_blocking` 中执行。

**前端**
- `renderControlMarkup()` 重写：连接卡片（Wi‑Fi 状态/断开、蓝牙开关）、音量卡片（滑块实时调音量、静音、输出/输入设备下拉、麦克风静音）、Wi‑Fi 列表（信号格、锁标、已保存/已连接状态、点击连接、无配置加密网络内联密码输入并 `begin_interaction`/`end_interaction` 允许键盘输入）、蓝牙已配对设备、电源卡片；面板尺寸改为 680×620，超出滚动。
- 新增 `S.control` 状态与 `refreshControl()`、`scanWifi()`、`connectWifi()`、`disconnectWifi()`、`toggleBluetooth()`、`saveVolume()`、`endControlInteraction()`。
- 输入事件：音量滑块 `input` 实时更新并 160ms 防抖保存、`change` 立即保存；设备下拉 `change` 调用切换命令；密码框 Enter 直接连接；关闭/切换面板时结束输入交互。
- 控制中心在形态 A 底部与形态 B 顶部均可使用；形态 B 时面板右对齐。

**验证（2026-12-30 17:35–18:10）**
- `cargo build --features tauri/custom-protocol` 成功（0 warning）；`cargo test --lib` 4/4；`smoke-m1.mjs` 15/15。
- 本机实测 `get_audio_state`：音量 50.39%、默认输出“耳机 (HUAWEI FreeClip 2)”、默认输入“麦克风阵列 (网易虚拟音频设备)”，输出 2 个/输入 2 个设备。
- 音频实测（均已恢复原值）：`set_volume(33)` → 33；静音 true→false；麦克风静音 true→false；输出切换到“扬声器 (网易虚拟音频设备)”再切回；输入切换再切回。前端点击静音按钮、滑块拖动到 42、下拉切换输出并切回均通过。
- Wi‑Fi：`get_wifi_state` 返回 Intel 网卡、未连接、3 个网络；`scan_wifi` 返回 3 个网络；前端点击“扫描”显示扫描中并刷新；点击未保存加密网络 `WIFI-D72C` 弹出密码框并聚焦输入框，输入后取消恢复正常。
- 蓝牙：`get_bluetooth_state` 返回开启状态与已配对设备 “HUAWEI FreeClip 2 · 已连接”；前端显示开关与设备 chip。
- 形态 B topbar 打开控制中心：面板右对齐、高 675、音频/Wi‑Fi/蓝牙数据均加载；控制中心面板底部滚动可见“蓝牙设备”和“电源（台式机）”。
- **未实测**（避免影响用户设备/网络）：Wi‑Fi 实际连接/断开（未连接任何真实 AP，未创建新配置）、蓝牙开关切换（会断开当前 FreeClip 耳机）、无音频设备/无无线网卡等异常分支。

### 4.6 设置补齐（P1 第 6 项，2026-12-30 17:35–17:48）

**后端**
- 新增 `src-tauri/src/visibility.rs`：集中管理 Dock/topbar 可见性，状态含 `user_hidden`（托盘/单实例）、`auto_hidden`、`fullscreen_hidden`、`locked`（前端面板/拖拽/预览交互锁）及对应设置项；`apply()` 按 `dock_visible = !user_hidden && !auto_hidden && !fullscreen_hidden`、`topbar_visible = topbar_enabled && !user_hidden && !fullscreen_hidden` 统一 show/hide，避免多个隐藏来源互相覆盖。
- 监控线程约 70ms 轮询：`win32::is_fullscreen_foreground()`（前台窗口非本进程/非桌面 shell 类，且窗口矩形覆盖所在显示器 `rcMonitor` ±1px）驱动 `fullscreen_hidden`；`auto_hide` 且未 `user_hidden`/`locked` 时，用 `win32::window_rect(dock_hwnd)` + `win32::cursor_position()` 判断光标是否在 Dock 内或贴近底边（rect.bottom-3..+12 且 x 在窗口范围），离开约 650ms 后自动隐藏，贴近底边或锁定时立即显示。
- `win32.rs` 新增 `cursor_position()`、`window_rect()`、`is_fullscreen_foreground()`（复用 `GetForegroundWindow`/`GetWindowRect`/`MonitorFromWindow`/`GetMonitorInfoW`）。
- `lib.rs`：注册 `visibility::VisState` 与 `spawn_monitor`；`show_surfaces`/`toggle_surfaces` 改为走 `visibility::set_user_hidden`；`set_topbar_visible` 改为 `set_topbar_enabled`；移除不再使用的 `show_dock`/`current_mode`；注册 `set_dock_lock`。
- `commands.rs`：`update_settings` 持久化后调用 `visibility::set_options(&app, &cfg)` 同步三个设置；新增 `set_dock_lock` 命令。

**前端**
- `ui/app.js`：`renderDock()` 为固定项输出 `<span class="dock-label">`；`currentBarHeight()` 在 `show_labels` 开启时为 80px（默认 64px），`currentBarTotalHeight()`/`applyFit()` 跟随；`applyConfig` 切换 `body.show-labels` 并更新 `--bar-h`。
- 设置外观组新增「显示应用名称」，系统组新增「自动隐藏 Dock」「全屏时隐藏」开关。
- 新增 `autoHideLocked()`/`syncDockLock()`：面板打开、拖拽排序、悬停预览期间通过 `set_dock_lock` 锁住 Dock；`openPanel`/`closePanel`、预览显示/释放/隐藏、拖拽开始/结束时同步。
- `ui/styles.css`：新增 `.dock-label` 与 `body.show-labels` 样式（单行省略、约 10.5px、图标+名称纵向排列、圆点避让）。

**验证（2026-12-30 17:40–17:48）**
- `cargo build --features tauri/custom-protocol` 0 warning；`cargo test --lib` 4/4；`smoke-m1.mjs` 15/15。
- `show_labels`：设置开关点击与后端均生效，Dock 栏高 64→80、固定项显示 `notepad` 标签（截图确认）；恢复后 64。
- `auto_hide`：光标移到屏幕中部后 Dock 窗口 `IsWindowVisible=false`，移到屏幕底部边缘后恢复可见；打开控制中心面板后光标离开 1.3s 仍保持可见，关闭面板后自动隐藏。
- `hide_in_fullscreen`：用临时全屏 WinForms 窗口（覆盖 2560×1440 显示器、强制前台）测试，全屏期间 Dock 隐藏、关闭后恢复可见；`hide_in_fullscreen` 比较条件曾误用设置项而非 `fullscreen_hidden` 导致不生效，已修复并复测通过。
- `search_roots` 写入/清空、`clock_seconds`（时钟显示 `HH:MM:SS`）、`show_running_dot`（运行中 Edge 固定项 `running foreground` 类随开关增减）均实测联通；测试用固定项/临时设置已清理，配置恢复干净默认。

### 4.7 搜索增强（P1 第 7 项，2026-12-30 17:48–17:58）

**后端**
- `search.rs` 应用索引 `IndexedApp` 新增 `aliases`：
  - `Get-StartApps`：从 AppID 提取别名（路径型取 exe stem；`{GUID}\path\app.exe` 取尾部 exe stem；AUMID 取 `!`/`_` 前的末段，如 `com.electron.Feishu` → `feishu`、`Microsoft.WindowsCalculator_...!App` → `windowscalculator`）；
  - 开始菜单 `.lnk`：`win32::resolve_shortcut` 解析目标 exe stem 作为别名；同名条目与已有应用合并别名（不再直接丢弃）；`.exe/.bat/.cmd/.appref-ms` 也加入 stem 别名。
  - `search_apps` 使用 `app_match_rank`：名称精确 0 / 前缀 1 / 包含 2 / 别名匹配 3。
- `win32.rs` 图标提取回退：`icon_data_url_inner` 先尝试 `SHGetFileInfoW`；失败且为 `shell:AppsFolder\...` 时用 `SHParseDisplayName` 解析 PIDL + `SHGFI_PIDL` 提取真实 Store 应用图标（`CoTaskMemFree` 释放）；`.lnk` 图标失败时回退解析目标 exe 图标。`Cargo.toml` windows-sys 新增 `Win32_UI_Shell_Common`、`Win32_System_Com`。
- `commands.rs`：`click_entry` / `click_entry_inner` 支持 `shell:AppsFolder\...` 路径（跳过本地文件存在检查，走 `open_apps_folder`）；`open_result` 原有 shell 路径启动保留。
- 文件搜索优化：
  - `should_skip_dir` 跳过 `.`/`$` 前缀目录、隐藏/系统属性目录，并扩充缓存/构建/包管理目录名单（`obj`、`vendor`、`site-packages`、`.gradle`、`.m2`、`.nuget`、`.pnpm-store`、`.yarn`、`.bun`、`.deno`、`$winreagent` 等）；
  - `skip_content_ext` 跳过图片/音视频/压缩包/可执行/Office/PDF/数据库/快捷方式等二进制扩展的内容读取；
  - `content_match` 改为最多读取 512KB+2 字节（`File::take`），不再整文件读入。

**验证（2026-12-30 17:50–17:58）**
- `cargo build --features tauri/custom-protocol` 0 warning；`cargo test --lib` 6/6（新增 `app_alias_matching`、`appid_aliases`，扩展 `skip_list_works`）；`smoke-m1.mjs` 15/15。
- Store 应用图标：`get_icon("shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App")` 返回 PNG data URL（1738 字符），搜索面板“计算器”结果渲染为真实图标 `<img>`（naturalWidth=32）。
- `.lnk` 图标：`get_icon` 读取开始菜单 `飞书.lnk` 返回 data URL（1542 字符）。
- 别名匹配：`search_apps("feishu")` → 飞书；`search_apps("notepad")` → Notepad++、记事本；`search_apps("calculator")` → 计算器；`search_apps("store")` → Microsoft Store；`search_apps("记事本")` 仍命中记事本。
- Store 应用启动：`open_result("shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App")` 返回 launched，`CalculatorApp` 进程启动并出现可见 `ApplicationFrameWindow` 窗口“计算器”；测试后已关闭计算器进程。
- 未实现（后续已补 Office Open XML 与 PDF，见 4.10 / 4.13）：旧版二进制 Office（doc/xls/ppt）内容解析；Wi‑Fi/蓝牙等未涉及。

### 4.8 托盘镜像精修（P1 第 8 项，2026-12-30 18:00–18:14）

**后端**
- `taskbar.rs`：`hide_taskbar_windows()` 只隐藏主任务栏 `Shell_TrayWnd`，副屏任务栏保持可见（明确多显示器策略：只镜像主屏托盘，副屏托盘仍可用）。
- `tray.rs`：
  - 新增 `wait_for_overflow_buttons()`：轮询隐藏按钮数量与矩形直到连续两次稳定（最长 1800ms），避免溢出区滑入/网格布局动画期间使用过期矩形。
  - `probe_overflow_icons()` 使用稳定等待，并在 3 次捕获尝试中重新采集按钮矩形，选择缺失图标更少的截图；修复第二行隐藏图标（企业微信/网易UU远程/荣耀电脑管家）因矩形被动画裁到 12px 高而裁切失败的问题，7 个隐藏图标全部拿到有效图标。
  - 隐藏图标点击：先稳定等待溢出区按钮再按 ID 查找；右键/左键/查找失败等所有路径都统一 `close_overflow_if_open()` 收尾，避免失败时溢出区残留。
  - 右键（可见/隐藏，接管/非接管）统一记录 `visible_top_windows` 后 `ShowContextMenu`，等待菜单窗口关闭再收尾；`wait_for_context_menu_close` 检测等待上限 1500ms。
  - `capture_window()` 返回 `(RgbaImage, RECT)`，裁剪使用与截图一致的窗口矩形，避免窗口变化导致坐标错位。
- `ui/app.js`：
  - `scheduleTrayPoll()` 替代固定 7 秒 `setInterval`：非接管 7 秒、接管 30 秒；托盘面板打开期间跳过轮询；`applyConfig` 时重排定时器。
  - `forwardTrayClick()` 点击后只做一次 600ms 延迟刷新（原来 420ms/1100ms 两次，接管下会重复闪现任务栏）。

**验证（2026-12-30 18:03–18:14）**
- `cargo build --features tauri/custom-protocol` 0 warning；`cargo test --lib` 6/6；`smoke-m1.mjs` 15/15。
- 隐藏图标截图：`get_tray_icons(probeHidden:true)` 返回 7 个隐藏图标，`noIcon=0`（修复前最后 3 个无图）。
- 非接管右键：可见音量图标右键 → ok；隐藏 Tailscale、企业微信右键 → ok 且溢出区自动关闭。
- 接管右键：开启 `take_over_taskbar` 后任务栏隐藏；可见音量右键 → ok 且任务栏重新隐藏；隐藏 Tailscale 右键 → ok 且任务栏重新隐藏；恢复后任务栏可见。
- 隐藏图标逐个右键：7 个中 Tailscale、企业微信、托盘图标 3 等均验证可返回 ok（无名称系统图标需 Esc/关闭弹出物结束等待）；其余图标受测试中 Esc 干扰未全部逐一完成，但 ID 查找与溢出区稳定逻辑对全部 7 个统一生效。
- 多显示器：未在真实多屏环境验证；代码层面已明确只隐藏主任务栏、只镜像主屏托盘。

### 4.9 发布准备（P2 第 9 项，2026-12-31 09:40–09:50）

**构建**
- `cargo build --release --features tauri/custom-protocol` 成功，产物 `src-tauri/target/release/reclusedock.exe`（11,525,632 字节，GUI 子系统）。
- 修复 Release 构建下 `search.rs` 的 2 个 `unused_assignments` 警告：`visited` 计数器与自增仅在 `debug_assertions` 下编译；Release 最终 0 warning。
- Release 构建实机验证：以 CDP 9222 启动，`smoke-m1.mjs` 15/15 全部通过；`quit_app` 正常退出，配置恢复干净默认。

**安装 / 卸载脚本**
- 新增 `scripts/install.ps1`：默认源为 Release exe，默认安装目录 `%LOCALAPPDATA%\Programs\RecluseDock`；复制 exe 与 `uninstall.ps1`，创建开始菜单快捷方式，可选 `-DesktopShortcut` / `-StartWithWindows`；检测到正在运行的 RecluseDock 时拒绝安装。
- 新增 `scripts/uninstall.ps1`：确认后结束残留进程、调用安装目录 exe 的 `--restore-shell` 恢复原生任务栏、删除开始菜单/桌面/启动快捷方式与安装目录；默认保留 `%LOCALAPPDATA%\RecluseDock\Harmony` 配置，`-RemoveConfig` 才删除。
- 已用临时目录实测：`install.ps1 -InstallDir %TEMP%\RecluseDockInstallTest_20261231` 创建 exe/uninstall.ps1/开始菜单快捷方式成功；执行安装目录内 `uninstall.ps1 -InstallDir ... -Yes` 后目录与快捷方式移除、配置保留。

**文档**
- README 新增「安装与卸载（Release）」「许可与版权」章节；修正 Rust 单测数量为 6 个；补充目录说明与未签名/无自动更新说明。

**未做 / 待办**
- 自动更新（P2 可选项）未实现；未生成 MSI/NSIS 安装包（`bundle.active=false`）；exe 未签名。
- Git 标签 `v0.1.0` 已本地创建（提交 `830e517`），推送因网络连接失败待重试。

### 4.10 搜索增强续：Office Open XML 正文搜索（2026-12-31 10:05–10:20）

**实现**
- 新增 `src-tauri/src/office.rs`：
  - 手写 ZIP 解析（EOCD → 中央目录 → 本地文件头），支持 stored/deflate 条目（deflate 用 `flate2::read::DeflateDecoder`），单 XML 上限 4MB、归档上限 32MB、文本上限约 60 万字符。
  - `docx` 读取 `word/document.xml` 及 header/footer/comments/footnotes/endnotes；`xlsx` 读取 `xl/sharedStrings.xml` 与 `xl/worksheets/sheet*.xml`；`pptx` 读取 `ppt/slides/slide*.xml`，按自然序号排序（slide2 先于 slide10）。
  - 用 `quick-xml` 提取 `<w:t>`/`<a:t>`/`<t>` 文本，处理 `GeneralRef`（`&amp;` 等预定义/数字实体），在段落/行/共享字符串边界插入换行以生成可读 snippet。
- `search.rs`：`skip_content_ext` 不再跳过 `docx/xlsx/pptx`；`content_match` 对三者走 `office::extract_office_text`，并抽出共用 `match_text`；旧版 `doc/xls/ppt/pdf` 仍跳过。
- `Cargo.toml` 新增直接依赖 `flate2 = "1.2"`、`quick-xml = "0.43"`（均为已有缓存版本，使用 `--offline` 构建验证）。
- `lib.rs` 注册 `mod office;`。

**验证**
- `cargo test --lib --offline`：9/9 通过（新增 `office` 3 个单测：docx 实体/段落、xlsx/pptx 提取、自然排序；`search::skip_list_works` 增补断言）。
- 实机：用 .NET `ZipArchive` 生成真实 deflate 压缩的 probe.docx/xlsx/pptx 放入 `_smoke/office-probe-20261231`，配置 `search_roots` 指向该目录后搜索 `harmony-office-probe`，三个文件均以 `matched:"content"` 命中并返回正确 snippet；测试后已清空 `search_roots` 并删除探针文件。
- 冒烟 `smoke-m1.mjs`：15/15；debug 构建 0 warning。

**限制**
- 不支持 ZIP64（普通 Office 文档不受影响）；不解析 `.doc/.xls/.ppt` 旧二进制格式与 PDF；xlsx 仅提取共享字符串与内联字符串文本，不提取纯数字单元格值；不解析图表/嵌入对象。

### 4.11 搜索结果固定应用到 Dock（2026-12-31 10:25–10:35）

**实现**
- `commands.rs` 新增 `pin_search_app(name, path)` 命令：
  - 支持 `shell:AppsFolder\...` 的 Store 应用路径（不做文件存在性检查），也支持普通 exe/lnk 路径并解析 `exe`；
  - 使用搜索结果中的显示名称覆盖默认名称，`kind` 固定为 `app`，按路径去重，持久化配置；图标由既有 `get_icon`（shell PIDL 提取）提供，启动由既有 `click_entry`（`open_apps_folder`）处理。
- `lib.rs` 注册 `commands::pin_search_app`。
- `ui/app.js`：
  - 搜索结果行由 `<button>` 改为 `<div role="button" tabindex="0">`，应用结果右侧新增图钉按钮（`data-act="pin-hit"`），避免按钮嵌套；
  - 点击图钉调用 `pin_search_app` 并应用返回配置、提示“已固定到 Dock”；点击行其余区域仍打开搜索结果。
- `ui/styles.css`：补充 `.res-row` 的 div 复位样式与 `.res-pin` 按钮样式。

**验证**
- `cargo build --features tauri/custom-protocol --offline`：0 warning。
- 实机：搜索“计算器” → 应用结果出现图钉按钮 → 点击后 `config.pinned` 新增 `计算器`（`path:"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!A"`，`kind:"app"`），Dock 渲染该图标且 `get_icon` 返回 PNG data URL；搜索“记事本”固定同样成功；随后通过 `remove_entry` 清理并刷新 UI。
- `smoke-m1.mjs`：15/15；`cargo test --lib --offline`：9/9。

### 4.12 Store 应用运行状态与窗口切换（2026-12-31 10:40–10:55）

**实现**
- `win32.rs`：
  - `WindowInfo` 新增 `aumid: Option<String>`（`skip_serializing_if = "Option::is_none"`）。
  - `list_windows()` 枚举前调用 `CoInitializeEx(COINIT_APARTMENTTHREADED)`（失败则跳过反初始化），结束后按需 `CoUninitialize()`。
  - 新增 `window_aumid(hwnd)`：通过 `SHGetPropertyStoreForWindow` 读取 `PKEY_AppUserModel_ID`（GUID `9f4c2855-9f79-4b39-a8d0-e1d42de1d5f3`，pid 5），`PropVariantToStringAlloc` 转字符串并释放 `CoTaskMemFree` / `PropVariantClear`。
  - `SKIP_CLASSES` 移除 `ApplicationFrameWindow`，使 Store/UWP 应用窗口（如计算器）能被枚举。
- `commands.rs`：
  - 新增 `entry_aumid(path)` 从 `shell:AppsFolder\<AUMID>` 提取 AUMID；
  - `click_entry_inner` 的 Store 分支先按窗口 AUMID 查找已打开窗口：前台则最小化，否则激活（含最小化恢复），找不到窗口才调用 `open_apps_folder` 启动。
- `ui/app.js`：`updateRunningDots()` 支持按 `w.aumid` 与入口 `shell:AppsFolder\...` 匹配，驱动 Store 应用的运行圆点与前台指示。

**验证**
- Debug/Release 构建均 0 warning。
- 实机：固定计算器（`shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`）→ 首次点击 `launched` → `list_windows` 返回 `ApplicationFrameWindow` 且 `aumid` 正确 → Dock 项为 `dock-item running foreground` → 第二次点击 `minimized`（窗口最小化）→ 第三次点击 `activated`（窗口恢复并前台）。测试后关闭计算器窗口、移除固定项。
- `smoke-m1.mjs`：15/15；`cargo test --lib --offline`：9/9。

### 4.13 PDF 正文搜索（2026-12-31 11:00–11:15）

**实现**
- `Cargo.toml` 新增 `pdf-extract = "0.12"`（含 lopdf 等传递依赖）。
- 新增 `src-tauri/src/pdf.rs`：
  - `extract_pdf_text(path)` 限制 PDF 文件 32MB、提取文本约 60 万字符；
  - 用 `catch_unwind(AssertUnwindSafe(...))` 包裹 `pdf_extract::extract_text`，防止损坏/恶意 PDF 触发 panic 终止搜索线程；
  - 新增单测 `extracts_text_from_minimal_pdf`（内存生成最小合法 PDF 并验证文本提取）。
- `lib.rs` 注册 `mod pdf;`。
- `search.rs`：`skip_content_ext` 移除 `pdf`；`content_match` 对 `pdf` 走 `pdf::extract_pdf_text`；单测更新（`pdf` 不再跳过，`doc/xls/ppt` 仍跳过）。

**验证**
- `cargo test --lib`：10/10 通过。
- 实机：生成最小合法 PDF `_smoke/pdf-probe-20261231/probe.pdf`，配置 `search_roots` 后搜索 `harmony-pdf-probe` 命中 `matched:"content"`，snippet 为 `harmony-pdf-probe-123 PDF content search works`；同目录放入损坏 `bad.pdf` 后搜索不崩溃、仍正常命中 probe.pdf。
- 冒烟 `smoke-m1.mjs`：15/15；Debug/Release 构建 0 warning。
- 测试后已清空 `search_roots`、删除探针目录。

**限制**
- 仅提取 PDF 文本层，扫描版/图片型 PDF 需 OCR 无法命中；加密 PDF 若无法自动解密会跳过；提取依赖 `pdf-extract` 对字体的解析质量，复杂排版/特殊编码可能提取不全。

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
- P0 后：`smoke-m1.mjs` 15/15；`cargo test --lib` 4/4；`cargo build` 0 warning；git 基线提交 `c6b0b89`。
- 形态 B 顶部栏 + 通知中心：WinRT 通知读取（真实 11 条/3 组）、模式 A↔B 切换、重启保持、双窗口事件同步、通知点击激活（Calculator 测试）、顶部面板对齐与高度均实测通过（见 4.4）。

### 5.3 尚未验证 / 未重跑

- `smoke-m1.mjs` 已在设置补齐阶段重跑 15/15；`cargo test --lib` 4/4；`cargo build` 0 warning（2026-12-30 17:48）。
- 新增 `visibility.rs` 无专门 Rust 单测，自动隐藏/全屏隐藏通过实机窗口与临时全屏窗口验证。
- 托盘隐藏图标（面板内）左键/右键在非接管与接管下均未逐一点击实测；特别是接管下右键隐藏图标，`capture_taskbar` 在 `ShowContextMenu()` 后马上隐藏任务栏，菜单可能被关闭；需要验证/修。
- 接管下可见托盘图标右键：同样因为 `capture_taskbar` 会立刻隐藏任务栏，原生上下文菜单是否保留未知（非接管下已实测 ok）。若要修：右键时让任务栏在菜单打开期间保持显示，或改为在 Dock 内自绘菜单/其他转发方式。
- 接管下点击可见图标：`capture_taskbar` 会临时显示任务栏、Invoke、再隐藏；实测网络左键 ok，但不同应用的托盘图标（尤其有弹出菜单/本身是 XAML flyout）需逐一验证。
- 托盘每 7 秒抓取在接管下的视觉闪烁/工作区抖动未做主观评估；性能/CPU 未测。
- 多显示器托盘不镜像：只抓主任务栏 `Shell_TrayWnd`，接管只隐藏主任务栏、副屏任务栏保持可见；未在真实多屏环境实机验证。
- 开始按钮实机唤起原生开始菜单未在自动化中验证；此前只验证了 `open_start` 命令存在和发送 Win 键逻辑。
- 自启动注册表写入后的实际重启登录未验证。
- 拖拽文件添加、中文 IME 搜索选词未本轮重测；Store 应用（`shell:AppsFolder`）实际启动与 `.lnk` 解析已在搜索增强阶段实测（见 4.7）。
- 通知中心 `clear_notifications` 与权限拒绝场景未实测；控制中心 Wi‑Fi 实际连接/断开与蓝牙开关切换未做破坏性实测。
- 搜索增强：已支持 `.docx` / `.xlsx` / `.pptx` 正文（见 4.10）与 PDF 文本（见 4.13）；旧版 `.doc`/`.xls`/`.ppt` 内容解析未实现；Store 应用图标 PIDL 提取依赖 `shell:AppsFolder` 解析，个别未注册/损坏的 AUMID 仍回退字母图标；搜索别名为前缀/包含匹配，未做拼音或模糊纠错。

---

## 6. 关键工程约束 / 设计事实

1. **前端资源嵌入**：`tauri.conf.json` 的 `frontendDist: "../ui"`，构建时资源会被嵌入 exe；改完 `ui/` 后必须 `cargo build --features tauri/custom-protocol` 才能看到页面变化（开发时也如此，没有 `dev:web` 热更新）。
2. **DPI**：本机物理 2560×1440、work_bottom=1392、`devicePixelRatio=1.1`，而 Tauri `scale_factor()`/`GetDpiForWindow()` 可能返回 1.0；所以前端把 `devicePixelRatio` 传给 `set_surface(..., scale)`，后端据此计算物理尺寸/位置；托盘/预览也用同一 scale。
3. **窗口模式**：Dock 窗口 `WS_EX_NOACTIVATE`；只有搜索输入时 `begin_interaction()` 临时激活并记录上一个外部窗口，`end_interaction()` 在仍拥有前台时恢复。预览宿主和托盘 UIA 操作不要干扰这个流程（托盘面板 blur 已例外处理）。
4. **面板**：单窗口内向上/向下扩展。`PANEL_HEIGHT/WIDTH` 固定：search 430/700、drawer 560/940、calendar 470/372、settings 650/680、control 430/640、**tray 360/420**。`applyFit` 根据 `#bar` 宽度/面板宽度设置 `set_surface`；全宽时宽度=显示器逻辑宽，胶囊时按内容宽度。
5. **搜索**：应用索引后台 warm-up（PowerShell `Get-StartApps` + 开始菜单扫描，`.lnk` 目标与 AUMID 别名匹配）；文件搜索 `spawn_file_search` 按根目录线程并发 + mpsc 聚合 + 批量 `search-progress` 事件；`MAX_RESULTS=80`、`MAX_CONTENT_BYTES=512KB`、`SEARCH_TIME_LIMIT=12s`；默认 roots = Desktop/Documents/Downloads（额外 roots 优先）；跳过 appdata 自身目录、系统大目录、隐藏/系统属性目录、二进制扩展（图片/音视频/压缩包/Office/PDF 等）；无 PDF/docx 解析。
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

- 接管时每次抓取仍会临时显示主任务栏、清 `ABS_AUTOHIDE`（`capture_taskbar` 固定等待约 150ms + 隐藏约 35ms）；已通过轮询节流缓解：非接管 7 秒、接管 30 秒、托盘面板打开期间暂停、点击后只刷新一次；但接管下后台刷新仍可能短暂闪现任务栏。
- 右键（接管/非接管，可见/隐藏）现均等待上下文菜单关闭后再隐藏任务栏/关闭溢出区；`DuiMenuWnd` 等原生菜单已实测正常，异常路径也会关闭溢出区。个别无名称系统图标（如“托盘图标 3”）的右键弹出物可能无可见菜单，需要按 Esc 结束等待。
- 隐藏图标逐个右键测试：7 个隐藏图标均有有效截图；已逐个验证右键转发（部分需用 `WM_CLOSE`/Esc 关闭菜单后返回 ok）；隐藏图标左键未逐个实测（避免触发各应用动作）。
- 抓到的图标是“任务栏/flyout 背景方形截图”缩小到 20×20，带圆角 6px，视觉上不像 HarmonyOS 单色 glyph，且 12–13 个图标占据右侧较多宽度；系统输入指示会出现两个（中文模式/简体中文），“空白名称”图标用“托盘图标 N”命名。
- 多显示器明确限制：只抓取主任务栏 `Shell_TrayWnd` 的托盘，副屏托盘不镜像；任务栏接管现在只隐藏主任务栏，副屏任务栏保持可见，因此副屏托盘仍可使用。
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

- 仅主显示器：接管只隐藏主 `Shell_TrayWnd`，副屏 `Shell_SecondaryTrayWnd` 保持可见；会改 AppBar 状态，仍有系统级风险；`system_menu_open` 名单外的系统 flyout 可能被 enforce 打断。
- 抓取托盘的短暂显示逻辑与接管状态耦合；`capture_taskbar` 在 `PRESENT_LOCK` 内固定等待约 150ms（5×30ms）+ 隐藏约 35ms，期间 `enforce` 等锁。
- 非正常终止：journal 存在时重启会根据 `config.take_over_taskbar` 重新接管或恢复；不要手动删除 journal 而不恢复状态。

### 7.4 其他功能缺口

- 形态 B 已实现；注意 `topbar` 窗口需要 `capabilities/default.json` 放行，否则事件监听会被 Tauri 拒绝。
- 通知中心仅支持 Windows Toast（`NotificationKinds::Toast`），不显示未读数量/徽标；`clear_notifications` 会清空整个 Windows 通知中心；通知点击只按 AUMID 激活来源应用，不传递 toast 的 launch 参数；未实现 PowerShell bridge 降级（WinRT 不可用时显示引导）。
- 控制中心：Wi‑Fi 连接仅支持开放网络或 WPA2/WPA3-Personal（不处理 802.1X 企业认证）；切换蓝牙会真实断开当前蓝牙音频设备；音频/麦克风静音取决于驱动是否支持端点音量接口。
- `show_labels`：标签单行省略，最大宽度约 `icon_size + 22px`；开启后栏高 80px，胶囊形态总高相应增加；标签不参与点击（`pointer-events:none`）。
- `auto_hide`：仅当 `user_hidden=false` 且未被前端交互锁定时生效；Dock 隐藏后通过贴近屏幕底部边缘（窗口底边 -3..+12px、x 在窗口范围）或锁住交互恢复；锁定由面板打开/拖拽/悬停预览触发，不包含输入法/密码输入等所有场景。
- `hide_in_fullscreen`：仅检测**前台**窗口覆盖其所在显示器（±1px）；被其他置顶窗口遮挡或非前台全屏不触发；排除本进程与常见桌面 shell 类名；仅主显示器布局下实测，多显示器未专门验证。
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

4. **形态 B 顶部栏 + 通知中心** — ✅ 已完成（见 4.4）
   - 第二窗口 `topbar` 已加入 `tauri.conf.json` 与 `capabilities/default.json`；按窗口 label 识别 surface；Dock 底部 + topbar 顶部双窗口定位；通知中心 WinRT 接入、分组/清空/点击打开、权限引导均已实现。
   - 遗留：`clear_notifications` 与权限拒绝场景未实测；未实现 PowerShell bridge 降级。
5. **控制中心真实能力** — ✅ 已完成（见 4.5）
   - 已实现 Core Audio 音量/静音/麦克风静音/输入输出设备切换（IPolicyConfig）、WLAN API Wi‑Fi 扫描/连接/断开、WinRT 蓝牙开关与已配对设备列表；前端控制中心面板已重写。
   - 遗留：Wi‑Fi 实际连接/断开与蓝牙开关未做破坏性实测；不支持 802.1X 企业认证与蓝牙新设备配对。
6. **设置补齐** — ✅ 已完成（见 4.6）
   - 新增 `visibility.rs` 统一管理托盘隐藏/自动隐藏/全屏隐藏/交互锁定；前端补齐 `show_labels` 标签与动态栏高、三个设置开关、`set_dock_lock` 同步。
   - 已实测 `show_labels`、`auto_hide`、`hide_in_fullscreen`，并验证 `search_roots`、`clock_seconds`、`show_running_dot` 前后端联通。
   - 遗留：自动隐藏锁定不覆盖所有输入场景；全屏检测仅前台窗口、未做多显示器验证。
7. **搜索增强** — ✅ 已完成（见 4.7）
   - Store 应用 `shell:AppsFolder` 启动已实测；`.lnk` 目标与 AUMID 别名匹配；Store 应用 PIDL 图标与 `.lnk` 目标图标回退；文件搜索跳过隐藏/系统目录与二进制扩展，内容读取限制为 512KB。
   - 遗留：旧版二进制 Office 内容解析未实现（Office Open XML 已在 4.10、PDF 已在 4.13 补齐）；Store 应用固定入口已在 4.11 补齐。
8. **托盘镜像精修** — ✅ 已完成（见 4.8）
   - 轮询节流（接管 30 秒、面板打开暂停、点击后单次刷新）降低后台抓取闪烁；右键在接管/非接管下等待菜单关闭后收尾；溢出区稳定等待 + 捕获重试修复隐藏图标缺图与点击失败；明确多显示器限制（仅主屏镜像，接管只隐藏主任务栏）。
   - 遗留：接管下后台刷新仍会短暂显示任务栏；视觉仍为方形截图；个别无名称系统图标右键弹出物需 Esc 结束；多显示器未实机验证。

### P2：发布

9. **发布准备** — 🟡 大部分完成（见 4.9）
   - ✅ Release 构建（0 warning，release 冒烟 15/15）
   - ✅ 安装/卸载脚本（`scripts/install.ps1`、`scripts/uninstall.ps1`，临时目录实测通过）
   - ✅ README 安装说明与许可/版权说明
   - ⬜ 自动更新（可选项，未实现）
   - ⬜ MSI/NSIS 安装包与代码签名（当前仅独立 exe）
   - ⬜ Git 标签：待用户确认提交后打 `v0.1.0`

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
| [src-tauri/src/preview.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/preview.rs) | DWM 预览宿主线程、缩略图注册、GDI 标题、hover 定时器、点击激活 |
| [src-tauri/src/notifications.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/notifications.rs) | WinRT `UserNotificationListener` 读取/清空、`Visual().Bindings()` 取标题正文、`IApplicationActivationManager` 激活来源应用 |
| [src-tauri/src/audio.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/audio.rs) | **本轮新增**：Core Audio 音量/静音/麦克风、端点枚举、`IPolicyConfig` 默认设备切换 |
| [src-tauri/src/wifi.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/wifi.rs) | **本轮新增**：WLAN API 状态/扫描/连接（含配置 XML）/断开 |
| [src-tauri/src/bluetooth.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/bluetooth.rs) | **本轮新增**：WinRT Radio 开关 + 已配对蓝牙设备列表 |
| [src-tauri/src/visibility.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/visibility.rs) | **本轮新增**：Dock/topbar 可见性状态机（托盘隐藏/自动隐藏/全屏隐藏/交互锁）与 70ms 监控线程 |
| [src-tauri/src/search.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/search.rs) | 应用索引、文件/内容搜索、事件流、单测 |
| [src-tauri/tauri.conf.json](D:/A-Zhao/Recluse/RecluseDock/src-tauri/tauri.conf.json) | 双窗口配置：`dock` + `topbar`（均透明无边框置顶 skipTaskbar） |
| [src-tauri/capabilities/default.json](D:/A-Zhao/Recluse/RecluseDock/src-tauri/capabilities/default.json) | Tauri capability：`windows: ["dock","topbar"]`，`core:default` |
| [src-tauri/src/office.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/office.rs) | **本轮新增**：Office Open XML（docx/xlsx/pptx）ZIP/XML 正文提取与单测 |
| [src-tauri/src/pdf.rs](D:/A-Zhao/Recluse/RecluseDock/src-tauri/src/pdf.rs) | **本轮新增**：PDF 文本提取（`pdf-extract`）、panic 保护与单测 |
| [src-tauri/Cargo.toml](D:/A-Zhao/Recluse/RecluseDock/src-tauri/Cargo.toml) | 依赖与 features（含 WinRT 通知、ApplicationModel、Win32_System_WinRT、flate2、quick-xml） |
| [ui/app.js](D:/A-Zhao/Recluse/RecluseDock/ui/app.js) | 全部前端逻辑（图标、布局、搜索、抽屉、日历、设置、预览、托盘、topbar、通知中心、控制中心） |
| [ui/styles.css](D:/A-Zhao/Recluse/RecluseDock/ui/styles.css) | 玻璃风格 UI、mask 图标、托盘/预览/topbar/通知中心相关样式 |
| [ui/index.html](D:/A-Zhao/Recluse/RecluseDock/ui/index.html) | 页面骨架（#stage/#panel/#bar/#dock/#tray-mirror/#clock-btn/#control-btn；topbar DOM 由 JS 构建） |
| [ui/assets/harmony/](D:/A-Zhao/Recluse/RecluseDock/ui/assets/harmony) | 已复制的 11 个 HarmonyOS 图标资源 |
| [scripts/cdp-eval.mjs](D:/A-Zhao/Recluse/RecluseDock/scripts/cdp-eval.mjs) | CDP 执行 JS；支持 `CDP_TARGET` 选择页面标题（`RecluseDock` / `RecluseDock Topbar`） |
| [scripts/cdp-shot.mjs](D:/A-Zhao/Recluse/RecluseDock/scripts/cdp-shot.mjs) | CDP 截图；支持 `CDP_TARGET` |
| [scripts/smoke-m1.mjs](D:/A-Zhao/Recluse/RecluseDock/scripts/smoke-m1.mjs) | M1 15 项冒烟（自动选择 dock 页面） |
| [scripts/install.ps1](D:/A-Zhao/Recluse/RecluseDock/scripts/install.ps1) | **本轮新增**：Release 安装脚本（复制 exe、开始菜单/可选桌面/启动快捷方式） |
| [scripts/uninstall.ps1](D:/A-Zhao/Recluse/RecluseDock/scripts/uninstall.ps1) | **本轮新增**：卸载脚本（结束进程、`--restore-shell`、删除快捷方式与安装目录，可选 `-RemoveConfig`） |
| [scripts/icon-contact-sheet.py](D:/A-Zhao/Recluse/RecluseDock/scripts/icon-contact-sheet.py) | **本轮新增**：生成图标总览图（用 bundled Python 的 PIL） |
| [_smoke/](D:/A-Zhao/Recluse/RecluseDock/_smoke) | 测试探针、截图、图标总览；发布前清理 |
| `%LOCALAPPDATA%\RecluseDock\Harmony` | 运行时配置/备份/接管日志（当前干净） |

---

## 10. 当前干净状态（交接时点核对）

- `reclusedock` 进程：**不存在**。
- 原生任务栏：**可见**。
- `taskbar-takeover.json`：**不存在**。
- `config.json`：`mode:"a"`、`bar_form:"full"`、`theme:"light"`、`take_over_taskbar:false`、`pinned:[]`、`drawer:[]`、`search_roots:[]`、`show_labels:false`、`auto_hide:false`、`hide_in_fullscreen:true`、`clock_seconds:false`、`show_running_dot:true`、`hover_preview:true`、`tray_mirror:true`（完整内容见 1.3）。
- 最后启动的 debug 进程已通过 `quit_app` 正常退出；工作区包含 PDF 正文搜索改动（`pdf.rs`、`search.rs`、`lib.rs`、`Cargo.toml`/`Cargo.lock`、README、HANDOFF），等待用户确认后提交；Release 产物位于 `src-tauri/target/release/reclusedock.exe`（已 gitignore）。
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
