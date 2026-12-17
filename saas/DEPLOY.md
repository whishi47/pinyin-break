# 学习休息站 SaaS 部署与使用指南

## 1. 服务器快速上线（`8.138.196.29`）

1. **停掉旧版单家庭家长端**（释放 `8765` / `8766` 端口）：
   ```bash
   systemctl stop pinyin-break-parent
   systemctl disable pinyin-break-parent
   ```

2. **上传代码并安装依赖**：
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
   - **重要（免重装现有孩子端）**：把 `TLS_CERT_PATH=/var/lib/pinyin-break-parent/server.crt` 和 `TLS_KEY_PATH=/var/lib/pinyin-break-parent/server.key` 取消注释，沿用原证书指纹，孩子电脑已安装的 2.3 客户端立刻能配对。
   - **阿里云安全组**放行 TCP `8765`（或通过 Nginx `80/443` 反代到 `127.0.0.1:8765`）以及 TCP `8766`（孩子端同步）。

4. **配置 systemd 启动**：
   ```bash
   cp /opt/pinyin-break/saas/pinyin-break-saas.service /etc/systemd/system/
   systemctl daemon-reload
   systemctl enable --now pinyin-break-saas
   systemctl status pinyin-break-saas
   ```

## 2. 给自家孩子马上用起来

1. 手机或电脑浏览器直接打开：`http://8.138.196.29:8765`（如挂了域名则访问 `https://你的域名`）。
2. 用管理员账号登录，进入右上角 **管理后台（`/admin`）**，生成一张卡密（或直接用管理员账号本身，管理员默认拥有 Plus 权益）。
3. 切回 **控制台（`/`）**，点 **「连接孩子电脑」→「绑定新电脑」**，得到 8 位配对码。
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
