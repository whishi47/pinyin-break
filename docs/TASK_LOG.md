# 学习休息站（PinyinBreak）任务日志与版本里程碑

## 当前归档版本：v2.4.1（2026-12-17）

### 本阶段已完成交付

0. **标准 Windows 图形化安装/卸载向导（`Setup.cs` v2.4.1）**
   - 替换原有的弹窗拷贝器为规范 3 步安装向导（欢迎与路径选择 → 安装进度条 → 完成页）；
   - 支持**自定义安装目录**（含「浏览…」选文件夹与目标磁盘剩余空间检测）、桌面快捷方式 / 开始菜单快捷方式 / 开机自启 / 安装后启动勾选、更换目录时自动清理旧目录残留；
   - 规范图形化卸载向导（可在 Windows「设置 → 应用」卸载），支持可选勾选「同时清除本机家长 PIN、配对信息和本地视频缓存」；
   - 完整保留 `/silent`（自动沿用已注册 `InstallLocation` 原路径静默覆盖）与 `/silent-uninstall` 以兼容应用内一键更新。

1. **多租户 SaaS 家长云控台与简易管理后台（`saas/`）**
   - **前后端重构**：采用 **Vue 3 + Element Plus + Vite + Vue Router** 重构家长端（`/`、`/materials`）与管理员后台（`/admin`、`/admin/keys`、`/admin/users`），手机抽屉菜单与桌面侧边栏自适应。
   - **数据库（MySQL）**：完成 `users`、`license_keys`、`devices`、`pair_codes`、`storage_blobs`、`assets` 6 张表结构与事务隔离。
   - **卡密与存储配额**：
     - 基础版买断（永久 500 MB / 单文件 100 MB / 1 台设备）；
     - 进阶版年卡（含基础永久 + 2 GB / 单文件 300 MB / 2 台）；
     - Plus 版年卡（含基础永久 + 10 GB / 单文件 512 MB / 3 台）；
     - 空间扩容卡（自动激活基础买断 + 叠加容量，并按总配额自动放宽单文件上限）；
     - 支持跨家庭 SHA-256 物理文件去重与引用计数清理。
   - **存储双模式**：支持 `local`（云服务器本地磁盘）与 `oss`（阿里云 OSS + CDN Type A 鉴权 / 预签名直链）一键切换。
   - **分页与检索**：素材库、卡密管理、用户管理均已接入后端分页（`page` / `page_size`）与筛选搜索。

2. **孩子端升级（v2.4.0）**
   - **302 OSS/CDN 下载与本地缓存优先**：支持跟随 302 跳转下载，并通过 Windows `GetDiskFreeSpaceExW` 检测磁盘空间；空间充足时本地持久化缓存，空间不足时自动淘汰未用缓存。
   - **防视频下载阻塞心跳**：后台每轮最多预拉取 1 个非计划视频，避免大视频队列阻塞远程指令和心跳上报；服务端增加传输在线态追踪。
   - **应用内安全检查更新**：设置面板新增「检查更新」按钮，通过证书指纹固定的 HTTPS 通道校验 `/release` 清单与安装包 SHA-256 后静默升级。
   - **静默部署脚本**：新增 `scripts/install-child.ps1` 与 `Setup.cs` `/silent` 支持。

3. **线上部署与代码仓库**
   - 云服务器 `8.138.196.29` 已部署 `pinyin-break-saas`（Web `8765` + 设备 HTTPS `8766` + MySQL `pinyin_break_saas`）。
   - 代码已推送至 GitHub（`whishi47/pinyin-break`）与 Gitee（`qiu-gaohua/pinyin-break`）。

4. **验证记录**
   - Python SaaS 集成测试 `python -m pytest saas/test_saas.py -v`：5 passed。
   - Rust 单元测试 `cargo test --offline cloud::tests`：3 passed。
   - Release 构建与安装包生成 `build.ps1`：通过。

---

## 下一阶段规划（v3.0 规划中）

- **孩子端 UI 与安装体验升级**：
  - 将孩子端界面层从原生 Win32 GDI 升级为现代桌面框架（推荐 **Tauri 2 + Vue 3 + Element Plus**，复用现有 Rust 核心引擎）；
  - 安装包升级为标准 **NSIS / WiX 向导**，支持自定义安装路径、快捷方式勾选、协议确认与规范卸载流程。
