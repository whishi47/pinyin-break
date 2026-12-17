# 拼音休息站

拼音休息站是一套 Windows 孩子端和家长管理后台，用于按游戏用时安排拼音打字或视频学习任务。

## 主要功能

- 识别 `C:\Users\Public\Desktop\JJ斗地主.lnk`，记录游戏用时
- 每轮游戏结束后锁定普通桌面，完成学习任务后解锁
- 支持内置题库、UTF-8 CSV 题库和 MP4 视频
- 视频任务检测到孩子离开镜头后自动暂停
- 家长后台查看状态、发布规则、上传素材和远程控制
- 孩子端通过云服务器 HTTPS 配对和同步

## 目录说明

- `Program.cs`、`Dashboard.cs`、`Rules.cs` 等是孩子端源码
- `Setup.cs` 是 Windows 安装程序
- `parent.py`、`parent.html` 和 `assets/` 是家长后台
- `build.ps1` 用于构建孩子端安装包

## 构建要求

- Windows 10 或 Windows 11
- .NET Framework 4.7.2
- Python 3.12 及家长后台依赖

生产部署时请单独配置服务器证书、服务账号和状态目录，不要把访问凭据提交到仓库。

## 使用方式

先在家长电脑打开后台，生成一次性 8 位配对码。孩子电脑安装 `PinyinBreak-Setup.exe`，在家长设置中输入配对码并设置家长 PIN。孩子端上线后，家长后台会持续显示状态和同步结果。

