# Windows 学习端 v3.0.0 构建与验收

基线为 `master` 的 `f3a21d7`（v2.4.1）。安装包为 [PinyinBreak-Setup.exe](../assets/PinyinBreak-Setup.exe)，版本、字节数和 SHA-256 以同目录的 [release.json](../assets/release.json) 为准。发布时需一起更新两份文件。本次仅构建本地产物。

## 实现与兼容

- `child-tauri/src/` 包含家长验证、五页设置、全屏学习界面。Vue 3 与 Element Plus 通过 Tauri 命令提交操作，通过事件接收同步、素材、题目、视频及人脸检测状态。
- `child-tauri/src-tauri/src/` 负责托盘、鉴权、计时、命令分发、全屏窗口和相机视频生命周期。主屏每 200 毫秒检查前台与置顶状态，副屏使用原生遮罩。学习期间目标游戏回到前台时会最小化。未安装全局键盘钩子。
- 直接引用 `src/model.rs`、`src/cloud.rs`、`src/media.rs` 和 `src/native.rs`。题库、WorkBuddy、PBKDF2、XML 序列化和相机检测沿用共享实现。根目录 Cargo 包保留 2.4.1 Win32 入口与回归测试，v3 安装包只分发 Tauri 学习端。
- 沿用 `%LOCALAPPDATA%\PinyinBreak\Data\session.xml`、备份、`Remote` 缓存和 `Outbox` 队列。已配对设备继续使用已保存的凭据。新配对和更新检查读取构建时嵌入的 `server-public.txt`，设备凭据与 PIN 哈希仅由 Rust 管理。
- 每 5 秒安排一次心跳，素材传输单独执行，同一时间各限一个请求任务。每轮最多预取一个计划外视频，计划内文件与播放中的视频优先保留。远程指令按序号与过期时间判断，家长编辑或正在学习时推迟应用新计划。家长后台中的下载入口与设备提示统一称为“学习端”，设备通信协议保持不变。
- Tauri 内置 NSIS 打包使用 `currentUser` 和简体中文向导。模板基于 tauri-bundler 2.8.1，授权文件在 `child-tauri/src-tauri/NSIS-LICENSE-MIT`。首次默认安装至 `%LOCALAPPDATA%\Programs\PinyinBreak`。后续沿用已登记的安装路径，兼容旧版卸载项的 InstallLocation 和旧更新参数 `/silent`。静默安装用 `/S`，应用内升级用 `/S /R` 以便重启。开启自启动时同步更新当前用户的 Run 项。

## 构建

使用 Windows x64 开发者 PowerShell，准备 MSVC、Windows SDK、WebView2、Rust MSVC 和 Node.js。本机使用 Rust 1.98.0、Node.js 22.20.0、Tauri CLI 2.10.1、NSIS 3.11。首次安装 CLI 可执行 `cargo install tauri-cli --version 2.10.1 --locked`。构建脚本核对 CLI 版本以匹配 NSIS 模板。

在仓库根目录执行以下命令。前两行运行共享核心测试和本地 HTTPS 验证。HTTPS 验证所需的 Python 依赖见 `parent-requirements.txt`。

```powershell
cargo test --locked
python -X utf8 scripts/verify-child-sync.py
.\build.ps1
```

`build.ps1` 在缺少 Vite 时执行 `npm ci`，再调用 Tauri 构建，复制安装包并重新计算清单。单独检查前端、Tauri 及 NSIS 时可从仓库根目录逐条执行以下命令。

```powershell
Set-Location .\child-tauri
npm ci
npm run build
cargo tauri build --bundles nsis -- --locked
Set-Location .\src-tauri
cargo test --locked --release --features custom-protocol
```

安装包原始输出为 `child-tauri/src-tauri/target/release/bundle/nsis/PinyinBreak_3.0.0_x64-setup.exe`。本机构建有一条 STATIC_VCRUNTIME 弃用警告，构建成功。安装包未做 Authenticode 签名。

## 学习端界面与命名

- 学习休息站为产品品牌，Windows 应用统一称为“学习端”。窗口、托盘、安装向导、桌面、开始菜单和卸载项使用该名称。可执行文件、互斥量、注册表键、下载地址及数据路径继续使用原有标识。
- 书本图标源文件为 `child-tauri/src/book.svg`。熊猫阅读与山谷插画为本次生成的原创素材，使用 WebP 随程序离线分发。家长验证、设置与学习页共用一套图标和配色。
- 这次界面调整仍为 3.0.0。已安装首版 3.0.0 的设备需要运行新安装包覆盖，版本比较会跳过同版更新。
- 本轮使用生产前端构建与模拟 Tauri 事件检查了 1040×740、850×580 设置窗口和 1440×900、1024×640 学习界面。短窗口允许设置区纵向滚动，保留固定的操作栏。SaaS 本地 6 项测试通过。
- 使用构建后 NSIS 模板中的迁移宏，在独立临时目录验证两类旧快捷方式改名、不同目标和名称冲突。为保留正在运行的学习端，本轮未在本机重新执行完整安装与卸载。

## 初版 3.0.0 本机验收记录（51d6e77）

| 项目 | 环境及结果 |
| --- | --- |
| 核心回归 | 10 项通过，0 项失败，默认跳过 6 项。覆盖旧 XML、题库、WorkBuddy 重考与加题、章节顺序和进度、重定向 URL、低磁盘淘汰、版本比较、远程指令和编辑期间策略。原生窗口测试使用独立桌面及模拟人脸状态。 |
| 本地 HTTPS | `scripts/verify-child-sync.py` 通过临时数据库和仓库的 `parent.py` 单独运行上述跳过项中的 4 个测试，共 7 次通过。覆盖一次性配对、错误指纹拒绝、设备上报、三科题库下发、交替任务、视频顺序、双向上传下载、去重及失败文件隔离。 |
| Tauri 测试 | 发布配置下 5 项通过，0 项失败，跳过实体摄像头 1 项。与根目录部分测试重合。 |
| 前端及安装包 | Vite 生产构建、Tauri x64 发布构建、NSIS 打包和根脚本产物同步均成功。 |
| WebView2 交互 | 隔离测试副本使用测试证书和本机 HTTPS 服务。验证 PIN 拦截、五页设置、枚举窗口、5 秒心跳、302 下载与缓存复用。远程开始后实测两块 1920×1080 屏幕均置顶覆盖，WorkBuddy 阅读、提交和错题重考提示正常，远程解锁后窗口隐藏。 |
| 安装与卸载 | 实际 v3 安装包在独立桌面完成中文向导、中文含空格路径、进度页、快捷方式和当前用户卸载项验证。再次执行 `/S` 沿用该目录。静默卸载后程序、快捷方式、卸载项清除，测试 XML 的 SHA-256 不变。 |
| 升级 | 用模拟的旧版 InstallLocation 检查 `/silent`。另用标记为 2.9.9 的隔离测试副本请求本机发布清单，错误摘要被拒绝，正确摘要触发真实 v3 安装包 `/S /R`，原目录重启后继续心跳。比对旧格式样本中的 PIN 盐及哈希、配对凭据、游戏路径、轮次计时、已读课程、指令序号和章节位置。 |

## 设备复验与回退

1. 使用测试账号，先退出旧版并备份整个 `%LOCALAPPDATA%\PinyinBreak\Data` 目录。记录旧版路径、当前游戏、学习轮次与未完成章节。备份含设备凭据，请仅保留在本机。
2. 在装有 v2.4.1 的测试设备上运行安装包，核对安装目录，验证原 PIN、配对状态和章节续播。在家长设置保存开机自启后，重新登录 Windows 核对托盘与启动项。
3. 使用实体摄像头检查离座暂停、回座续播、三档倍速、自然播完切章。用实际游戏检查 Alt+Tab、独占全屏、双屏与紧急 PIN 解锁。本轮未接入实体摄像头、真实游戏或生产 SaaS、OSS/CDN。
4. 需要回退时，先退出 v3 并另存最新数据，卸载后使用基线提交中的 v2.4.1 安装包重新安装，必要时恢复升级前备份。恢复旧备份会覆盖升级后产生的进度。
