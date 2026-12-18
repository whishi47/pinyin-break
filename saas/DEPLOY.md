# 学习休息站 SaaS 部署与使用指南

## 1. 服务器快速上线（`8.138.196.29`）

1. **停掉旧版单家庭家长端**（释放 `8765` / `8766` 端口）：
   ```bash
   systemctl stop pinyin-break-parent
   systemctl disable pinyin-break-parent
   ```

2. **构建家长端并上传代码**

   每次从源码部署前，先进入 `saas/frontend/` 执行以下命令。将生成的 `saas/static/dist/` 与 Python 服务一起部署，保留目录结构。缺少前端产物时服务会回到旧模板。

   ```sh
   npm ci
   npm run build
   ```

   在服务器安装依赖。

   ```bash
   mkdir -p /opt/pinyin-break /var/lib/pinyin-break-saas
   # 把仓库中的 saas/ 和 assets/ 同步到 /opt/pinyin-break/
   python3 -m venv /opt/pinyin-break/.venv
   /opt/pinyin-break/.venv/bin/pip install -r /opt/pinyin-break/saas/requirements.txt
   ```

3. **准备配置文件**：
   ```bash
   cp /opt/pinyin-break/saas/.env.example /etc/pinyin-break-saas.env
   vim /etc/pinyin-break-saas.env
   ```
   - 填好 `MYSQL_*`、`ADMIN_USERNAME`、`ADMIN_PASSWORD`。
   - **重要（免重装现有学习端）**：把 `TLS_CERT_PATH=/var/lib/pinyin-break-parent/server.crt` 和 `TLS_KEY_PATH=/var/lib/pinyin-break-parent/server.key` 取消注释，沿用原证书指纹，孩子电脑已安装的 2.3 客户端立刻能配对。
   - **阿里云安全组**放行 TCP `8765`（或通过 Nginx `80/443` 反代到 `127.0.0.1:8765`）以及 TCP `8766`（学习端同步）。

4. **配置 systemd 启动**：
   ```bash
   cp /opt/pinyin-break/saas/pinyin-break-saas.service /etc/systemd/system/
   systemctl daemon-reload
   systemctl enable --now pinyin-break-saas
   systemctl status pinyin-break-saas
   ```

## 2. 给自家孩子马上用起来

1. 手机或电脑打开网站首页，点击「家长登录」。公网部署请使用 HTTPS 并启用安全 Cookie。
2. 用管理员账号登录，进入菜单中的 **管理后台（`/admin`）**，生成一张卡密（或直接用管理员账号本身，管理员默认拥有 Plus 权益）。
3. 切回 **控制台（`/dashboard`）**，点 **「配对学习端」→「绑定新电脑」**，得到 8 位配对码。
4. 在孩子电脑打开学习休息站 →「设备配对」输入 8 位配对码即可完成配对。

## 3. 无缝切换到阿里云 OSS + CDN

后续用户增多时，无需迁移旧数据（系统自动兼容已存在的本地文件），只需在 `/etc/pinyin-break-saas.env` 修改：
```ini
STORAGE_BACKEND=oss
OSS_ENDPOINT=https://oss-cn-shenzhen.aliyuncs.com
OSS_BUCKET=你的Bucket名
OSS_ACCESS_KEY_ID=你的AccessKeyId
OSS_ACCESS_KEY_SECRET=你的AccessKeySecret
CDN_DOMAIN=https://cdn.你的域名.com
CDN_AUTH_KEY=你的CDN鉴权Key
```
然后执行 `systemctl restart pinyin-break-saas` 即可生效。

## 4. 注册和密码恢复

首次启动会自动建立 `account_emails`、`mail_codes` 和 `smtp_settings` 三张表。原账号继续用用户名登录，升级后需重新登录一次。密码变更会使旧会话失效。

1. 用管理员登录，在「管理员后台 → 站点与邮箱设置」填写发件邮箱、SMTP 域名和授权码。支持 465 隐式 TLS 或 587 STARTTLS。发件地址同时作为 SMTP 登录账号。
2. 保存后点击「发送测试邮件」，在发件邮箱确认收件，再打开「启用邮箱验证」并保存。测试使用已保存的配置。授权码加密存储，页面不回显。保持站点 `SAAS_SECRET_KEY` 或自动生成的密钥文件稳定，变更后需重新录入授权码。
3. 启用前可用用户名注册，启用后注册页默认验证邮箱。已有用户登录后在「账号安全」绑定邮箱，填写验证码和当前密码。未绑定邮箱的旧账号忘记密码时由管理员核实身份后重置。
4. 在登录页点击「忘记密码」，用已绑定邮箱接收六位验证码并设置新密码。验证码 10 分钟有效，同一用途 60 秒后可重发，最多尝试 5 次。反向代理部署时请注意发件限流按服务端看到的来源 IP 计算，单个地址 10 分钟最多 20 次。
