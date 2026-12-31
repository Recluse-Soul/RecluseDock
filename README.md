# RecluseDock

HarmonyOS 风格的 Windows 11 底部 Dock / 任务栏替代工具。Tauri 2（Rust）+ 无构建的原生 HTML/CSS/JS 前端，不使用前端框架。

## 功能现状

**已完成**
- 底部栏：完整形态 / 胶囊形态（`bar_form`），浅色 / 深色主题
- 开始菜单、应用搜索（名称、文件名、文件内容）、抽屉九宫格、固定项、运行中指示
- 日历面板（月份导航、今日高亮）
- 托盘镜像：接管原生任务栏后，把系统托盘图标显示到 Dock 右侧
- 托盘图标转发：左键调用 / 右键原生菜单，支持溢出区里的隐藏图标；溢出区稳定等待与截图重试、接管/非接管右键菜单关闭后收尾、轮询节流（接管 30 秒 / 面板打开暂停）
- 窗口悬停预览（DWM 缩略图）与悬停放大
- 任务栏接管：隐藏原生任务栏，异常退出后自动恢复（`taskbar-takeover.json`）
- 形态 B 顶部栏：顶部左侧通知中心入口、右侧托盘镜像 / 时间日期 / 控制中心，底部保留开始、搜索与 Dock
- 通知中心：WinRT `UserNotificationListener` 读取 Windows 通知，按应用分组、清空、点击打开来源应用，权限引导（无未读徽标）
- 控制中心真实能力：Core Audio 音量/静音/麦克风静音、音频输出/输入设备枚举与切换；WLAN API Wi‑Fi 扫描/连接/断开；WinRT 蓝牙开关与已配对设备列表；电池状态
- 设置补齐：Dock 图标下显示应用名称（`show_labels`，栏高自动增高）、自动隐藏 Dock（`auto_hide`，鼠标离开后收起、贴近屏幕底部恢复）、全屏应用时隐藏 Dock 与顶部栏（`hide_in_fullscreen`）
- 搜索增强：Store 应用 `shell:AppsFolder` 启动与真实图标提取、`.lnk` 目标/AUMID 别名匹配（如 `notepad` 命中记事本、`calculator` 命中计算器）、`.lnk` 图标回退、文件搜索跳过隐藏/系统目录与二进制扩展；支持 Office Open XML 文档（`.docx` / `.xlsx` / `.pptx`）正文内容搜索（直接解析 ZIP + XML，无需安装 Office）与 PDF 正文搜索；搜索结果中的应用（含 Store 应用）可直接点击图钉固定到 Dock
- Store 应用运行状态与切换：读取窗口 `System.AppUserModel.ID`（含 `ApplicationFrameWindow`），固定后的 Store 应用支持运行圆点/前台指示，点击时已在前台则最小化、已打开则激活、未运行才启动

**未完成 / 占位**
- 通知中心清空/权限拒绝场景与 Wi‑Fi 实际连接、蓝牙开关未做破坏性实测；旧版二进制 Office（`.doc`/`.xls`/`.ppt`）内容解析未实现；多显示器托盘未镜像（仅主屏，副屏任务栏保持可见）

更详细的开发记录、排错结论与遗留任务见 [HANDOFF.md](HANDOFF.md)。

## 环境要求

- Windows 11（任务栏接管依赖 Win11 XAML 任务栏；Win10 仅基础 Dock 可用）
- Rust stable（MSVC 工具链）
- Node.js 18+（仅测试脚本与 Tauri CLI 需要）
- WebView2 Runtime（Win11 自带）
- Visual Studio Build Tools（C++ 生成工具）

## 构建与运行

前端是 `ui/` 下的纯静态文件，无需打包；Tauri 通过 `frontendDist: "../ui"` 直接嵌入。

```powershell
# 调试构建（推荐，产物：src-tauri\target\debug\reclusedock.exe）
cd src-tauri
cargo build --features tauri/custom-protocol
.\target\debug\reclusedock.exe

# 或使用 Tauri CLI
npm run dev
```

```powershell
# Release（当前 tauri.conf.json 中 bundle.active=false，仅生成 exe）
cd src-tauri
cargo build --release --features tauri/custom-protocol
# 产物：src-tauri\target\release\reclusedock.exe
```

注意事项：
- 若环境变量中存在 `DOTNET_STARTUP_HOOKS`，构建前请先清空，否则可能被继承进构建进程。
- 应用单实例运行，启动后常驻托盘区域；再次启动只会唤起已有实例。

## 安装与卸载（Release）

先完成 Release 构建，再运行安装脚本：

```powershell
# 默认安装到 %LOCALAPPDATA%\Programs\RecluseDock，并创建开始菜单快捷方式
powershell -ExecutionPolicy Bypass -File scripts\install.ps1

# 可选：同时创建桌面快捷方式 / 开机启动快捷方式
powershell -ExecutionPolicy Bypass -File scripts\install.ps1 -DesktopShortcut -StartWithWindows

# 指定其他源文件或安装目录
powershell -ExecutionPolicy Bypass -File scripts\install.ps1 -Source .\src-tauri\target\release\reclusedock.exe -InstallDir D:\Apps\RecluseDock
```

卸载（默认保留配置；安装时已把 `uninstall.ps1` 复制到安装目录）：

```powershell
powershell -ExecutionPolicy Bypass -File scripts\uninstall.ps1
# 跳过确认 / 同时删除配置目录
powershell -ExecutionPolicy Bypass -File scripts\uninstall.ps1 -Yes -RemoveConfig
```

说明：
- 安装前需先退出正在运行的 RecluseDock；卸载脚本会结束残留进程并调用 `--restore-shell` 恢复原生任务栏。
- 当前只生成独立 exe，不生成 MSI/NSIS 安装包，也未实现自动更新；exe 未签名，首次运行可能触发 SmartScreen 提示。

## 测试

```powershell
# Rust 单元测试（search / icon 探针，共 6 个）
cd src-tauri
cargo test --lib
```

端到端冒烟（`scripts/smoke-m1.mjs`，15 项检查）：

```powershell
# 1. 以 CDP 9222 启动应用
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
.\src-tauri\target\debug\reclusedock.exe

# 2. 另开终端运行冒烟（会改写配置并在结束时还原）
node scripts\smoke-m1.mjs
```

冒烟依赖 `_smoke/content-probe.txt` 与 `_smoke/name-probe-7b1c.txt` 两个探针文件，请勿删除。

## 配置与数据

- 配置目录：`%LOCALAPPDATA%\RecluseDock\Harmony\`
  - `config.json`：设置、固定项、抽屉项
  - `config.json.bak`：上一次有效配置
  - `taskbar-takeover.json`：接管期间记录的原任务栏状态，用于恢复
- 重置：先退出应用（托盘菜单或调用 `quit_app`），再删除 `config.json` 即可。
- 任务栏接管开关在设置里（`take_over_taskbar`），退出应用会自动恢复原生任务栏。

## 目录结构

| 路径 | 说明 |
|---|---|
| `ui/` | 前端页面（`index.html`、`app.js`、`styles.css`、`assets/harmony/` 图标） |
| `src-tauri/src/` | Rust 后端（`lib.rs` 入口、`commands.rs` 命令、`tray.rs` 托盘、`taskbar.rs` 接管、`preview.rs` 预览、`notifications.rs` 通知中心、`audio.rs` 音频、`wifi.rs` Wi‑Fi、`bluetooth.rs` 蓝牙、`visibility.rs` 自动隐藏/全屏隐藏、`search.rs` 搜索、`office.rs` Office 文档正文提取、`pdf.rs` PDF 文本提取、`win32.rs` Win32 封装、`config.rs` 配置） |
| `src-tauri/tauri.conf.json` | Tauri 窗口与打包配置 |
| `icons/` | 原始图标素材（37 个 PNG） |
| `scripts/` | 安装/卸载（`install.ps1`、`uninstall.ps1`）、冒烟测试（`smoke-m1.mjs`）、CDP 辅助（`cdp-eval.mjs`）、图标生成脚本 |
| `_smoke/` | 冒烟测试用的探针文本文件 |
| `HANDOFF.md` | 交接文档：完成度、验证记录、已知风险与任务清单 |
| `HarmonyImages/` | 设计参考图 |

## 已知限制

- 仅支持主显示器：只镜像主任务栏托盘，副屏托盘不显示；任务栏接管只隐藏主任务栏，副屏任务栏保持可见。
- 任务栏接管依赖 Win11 XAML 任务栏；接管期间每次抓取托盘仍会短暂显示主任务栏（Dock 已固定在屏幕底部不会跳动，但半透明背景下可能隐约透出）；已通过轮询节流（接管 30 秒、面板打开暂停、点击后单次刷新）减少后台抓取。
- 托盘右键（可见/隐藏，接管/非接管）会等待上下文菜单关闭后再隐藏任务栏/关闭溢出区；个别无名称系统图标（如“托盘图标 3”）的右键弹出物可能没有可见菜单，需要按 Esc 结束等待。
- 托盘面板打开期间不做实时刷新，依赖轮询（非接管 7 秒 / 接管 30 秒）与操作后单次刷新。
- 通知中心仅显示 Windows Toast 通知，不显示未读数量；首次读取需要系统允许通知访问，若被拒绝可在面板内打开 Windows 通知设置后重试；点击通知只按来源应用 AUMID 打开应用，不传递 toast 启动参数；清空会清空整个 Windows 通知中心。
- Wi‑Fi 连接支持开放网络与 WPA2/WPA3-Personal（不支持 802.1X 企业认证）；蓝牙仅支持开关与查看已配对设备，不支持在控制中心配对或断开单个设备；切换蓝牙会真实断开当前蓝牙音频设备；麦克风静音依赖声卡驱动是否支持采集端点静音。
- 自动隐藏（`auto_hide`）在面板打开、拖拽排序或悬停预览期间会锁定显示；全屏隐藏（`hide_in_fullscreen`）仅检测覆盖所在显示器的前台窗口，被其他置顶窗口遮挡或非前台全屏不会触发；应用名称标签单行省略显示。
- 搜索解析纯文本类文件（前 512KB）、`.docx` / `.xlsx` / `.pptx` 的 XML 正文与 PDF 文本（最大 32MB，文本上限约 60 万字符；不解析旧版 `.doc`/`.xls`/`.ppt`；PDF 为文本层提取，扫描件需 OCR 无法命中）；Store 应用图标通过 `shell:AppsFolder` PIDL 提取，个别异常 AUMID 会回退为字母图标；搜索别名匹配不支持拼音或模糊纠错。
- 图标与视觉素材来自 HarmonyOS，仅用于个人学习与本地使用，版权归原厂所有。

## 许可与版权

- 本项目代码尚未声明开源许可证；如需公开分发或商用，请先与作者确认许可证。
- `ui/assets/harmony/`、`icons/`、`HarmonyImages/` 中的图标与视觉素材来自 HarmonyOS，版权归原厂所有，仅用于个人学习与本地使用，不得用于商业再分发。
