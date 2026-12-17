# 学习休息站 SaaS 家长控制台与卡密系统设计规格

**日期**：2026-12-17
**状态**：已确认

---

## 1. 背景与目标

当前版本的家长后台（`parent.py`）为单家庭本机服务，管理页面固定监听 `127.0.0.1:8765`，在云端部署时必须通过 SSH 端口转发访问，无法在手机浏览器直接操作，也不具备多用户隔离、卡密商业授权、存储配额管理与 OSS/CDN 分发能力。

本次升级目标是建设一套**单服务双端口的多租户 SaaS 平台**，做到：
1. **家长控制台（`/`）与简易管理员后台（`/admin`）合并部署在同一服务内**，按路径区分权限，手机与电脑浏览器均可直接访问。
2. **多家庭账号体系 + 卡密激活与存储扩容**：家长注册账号后输入卡密激活；基础版一次性买断（默认 500 MB 总空间、单文件 100 MB、1 台设备），进阶版（2 GB / 300 MB / 2 台 / 年）、Plus 版（10 GB / 512 MB / 3 台 / 年）及独立空间扩容卡按年计费。
3. **存储层双模式（Local 本地磁盘 / 阿里云 OSS + CDN）**：通过环境变量一键切换，立即可用本地磁盘跑通并上线给自家孩子使用，填好阿里云 OSS/CDN 参数后无缝切换云存储与 CDN 分发。
4. **孩子端零等待兼容 + 本地缓存优先与低磁盘回退**：`8766` HTTPS 设备端口向后兼容现有 2.3 孩子端协议（按每台设备独立 43 位 Bearer Token 实现多租户隔离）；新版 Rust 孩子端增强支持 302 跳转拉取 OSS/CDN 直链，并在本地磁盘空间不足时自动淘汰未用缓存或回退按需/云端直读，最大化节省 CDN 流量成本。

---

## 2. 总体架构与模块划分

在仓库根目录新增独立目录 `saas/`（保留原 `parent.py` 供旧版参考），目录边界如下：

- `saas/config.py`：环境变量加载、默认值与配置校验（MySQL 连接、Session 密钥、初始管理员账号、存储后端 `local|oss`、OSS/CDN 参数、监听地址与端口、HTTPS 证书路径、安装包路径）。
- `saas/db.py`：MySQL 连接管理（PyMySQL）、幂等建表脚本（`init_schema`）、事务辅助函数。
- `saas/storage.py`：统一 `StorageBackend` 抽象层：
  - `LocalStorage`：写入 `<DATA_DIR>/blobs/<sha256>`，支持 HTTP Range 流式下载。
  - `OssStorage`：集成阿里云 `oss2` 上传至 `blobs/<sha256>`，下载优先签发带时效的 CDN URL（未配置 CDN 域名或鉴权键时回退 OSS 预签名 URL）。
- `saas/validators.py`：复用的 CSV/TSV 题库与 MP4 视频格式/大小/路径校验与流式 SHA-256 摘要计算。
- `saas/plans.py`：套餐档位定义、卡密生成与兑换规则、到期降级与实时配额计算。
- `saas/auth.py`：密码哈希（`werkzeug.security` `scrypt`）、登录态 Session、CSRF 令牌与家长/管理员鉴权装饰器。
- `saas/web_app.py`：公网 Web 应用（家长端 `/`、注册登录、卡密兑换、设备管理、素材库、孩子端下载、以及管理员后台 `/admin/*`）。
- `saas/device_app.py`：孩子端 HTTPS 设备接口（`/pair`、`/sync`、`/library`、`/upload/<identity>/<encoded_name>`、`/files/<identity>`），基于每设备唯一 Bearer Token 隔离多租户数据。
- `saas/app.py`：主入口，启动 Cheroot 双端口服务（公网 Web 端口 + `8766` 设备 HTTPS 端口），并自动初始化数据库与默认管理员账号。
- `saas/templates/` & `saas/static/`：移动端优先（Mobile-First）的响应式 HTML 模板与 CSS/JS，无重型前端构建依赖，手机微信/浏览器与桌面浏览器开箱即用。
- `saas/requirements.txt`：服务端 Python 依赖（`Flask`, `cheroot`, `cryptography`, `PyMySQL`, `oss2`）。
- `saas/pinyin-break-saas.service`：Linux systemd 生产部署模板与 `.env.example` 配置示例。
- `src/cloud.rs` & `src/app.rs` & `src/media.rs`：孩子端增强（支持下载跟随 302 跳转至 HTTPS CDN/OSS、Windows `GetDiskFreeSpaceExW` 剩余空间检测、低空间淘汰未用缓存及按需拉取/云端直读回退）。

---

## 3. MySQL 数据模型（6 张表）

使用 `utf8mb4` 字符集与 InnoDB 引擎，所有多租户写操作在事务内执行：

### 3.1 `users`（家长与管理员账号）
| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `id` | `BIGINT AUTO_INCREMENT PK` | 用户 ID |
| `username` | `VARCHAR(64) UNIQUE NOT NULL` | 登录用户名（手机号或自定义账号） |
| `password_hash` | `VARCHAR(255) NOT NULL` | `scrypt` 加盐密码哈希 |
| `role` | `ENUM('parent','admin') NOT NULL DEFAULT 'parent'` | 角色 |
| `plan_tier` | `ENUM('none','basic','pro','plus') NOT NULL DEFAULT 'none'` | 当前激活档位 |
| `base_lifetime` | `TINYINT(1) NOT NULL DEFAULT 0` | 是否已拥有基础买断资格（永久 500MB） |
| `plan_expires_at` | `DATETIME NULL` | 高阶年卡到期时间（NULL 表示无高阶年卡或仅基础买断） |
| `addon_bytes` | `BIGINT NOT NULL DEFAULT 0` | 生效中的扩容包字节数 |
| `addon_expires_at` | `DATETIME NULL` | 扩容包到期时间（NULL 表示永久） |
| `custom_quota_bytes` | `BIGINT NULL` | 管理员手动覆盖的总配额（优先于自动计算） |
| `disabled` | `TINYINT(1) NOT NULL DEFAULT 0` | 是否被管理员停用 |
| `created_at` | `DATETIME NOT NULL` | 创建时间 |

**实时有效权益计算（`effective_entitlement(user, now)`）**：
- 若 `plan_tier in ('pro', 'plus')` 且 `plan_expires_at > now`：按对应高阶档位权益（`pro`: 2 GB / 单文件 300 MB / 2 台；`plus`: 10 GB / 单文件 512 MB / 3 台）。
- 否则若 `base_lifetime == 1` 或 `plan_tier == 'basic'`：按基础买断权益（500 MB / 单文件 100 MB / 1 台）。
- 否则：未激活（0 B / 0 台，仅允许访问激活页和下载页）。
- 若 `addon_bytes > 0` 且（`addon_expires_at IS NULL` 或 `addon_expires_at > now`）：总空间叠加 `addon_bytes`。
- 若 `custom_quota_bytes IS NOT NULL`：总空间以管理员设定为准。
- **到期降级原则**：高阶/扩容到期后，不删除既有素材、不阻断孩子端读取本地缓存与现有计划，仅在 `已用空间 >= 有效总空间` 时阻止新上传并提示清理旧素材或续费扩容。

### 3.2 `license_keys`（卡密表）
| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `id` | `BIGINT AUTO_INCREMENT PK` | 主键 |
| `code` | `VARCHAR(32) UNIQUE NOT NULL` | 卡密字符串（如 `PB-XXXX-XXXX-XXXX`） |
| `key_type` | `ENUM('basic_lifetime','pro_yearly','plus_yearly','storage_addon') NOT NULL` | 卡密类型 |
| `quota_bytes` | `BIGINT NOT NULL DEFAULT 0` | 扩容卡字节数（或档位参考空间） |
| `duration_days` | `INT NOT NULL DEFAULT 0` | 有效天数（0 表示永久，如基础买断） |
| `status` | `ENUM('unused','used','revoked') NOT NULL DEFAULT 'unused'` | 状态 |
| `used_by_user_id` | `BIGINT NULL` | 兑换用户 ID |
| `used_at` | `DATETIME NULL` | 兑换时间 |
| `note` | `VARCHAR(255) NOT NULL DEFAULT ''` | 管理员备注（如电商批次） |
| `created_by_user_id` | `BIGINT NULL` | 创建该卡密的管理员 ID |
| `created_at` | `DATETIME NOT NULL` | 生成时间 |

**卡密兑换规则（事务 `SELECT ... FOR UPDATE` 防并发双花）**：
- `basic_lifetime`：设置 `base_lifetime = 1`，若当前 `plan_tier == 'none'` 则设为 `basic`。
- `pro_yearly` / `plus_yearly`：同时赋予 `base_lifetime = 1`（保底永久基础版），设置对应 `plan_tier`；若原高阶未过期且同档或升级，从原到期日/当前时间较大者叠加 `duration_days`（365 天）。
- `storage_addon`：要求账号已激活（或允许激活后叠加），累加 `addon_bytes` 并设置/顺延 `addon_expires_at`。

### 3.3 `devices`（孩子端设备表）
| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `id` | `BIGINT AUTO_INCREMENT PK` | 设备 ID |
| `user_id` | `BIGINT NOT NULL INDEX` | 所属家长 ID |
| `name` | `VARCHAR(64) NOT NULL` | 设备名称（如“客厅电脑”） |
| `token` | `CHAR(43) UNIQUE NOT NULL` | 设备唯一 Bearer Token（URL-safe 43 字符） |
| `status_json` | `TEXT NULL` | 最近上报的设备状态 JSON |
| `policy_json` | `MEDIUMTEXT NULL` | 当前已发布学习计划 JSON |
| `policy_revision` | `INT NOT NULL DEFAULT 0` | 策略递增版本号 |
| `command_json` | `TEXT NULL` | 当前待执行指令 JSON（`start` / `release`） |
| `command_seq` | `INT NOT NULL DEFAULT 0` | 指令递增编号 |
| `last_seen_at` | `DATETIME NULL` | 最近同步时间 |
| `created_at` | `DATETIME NOT NULL` | 绑定时间 |

### 3.4 `pair_codes`（一次性配对码表）
| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `code` | `CHAR(8) PK` | 8 位随机数字配对码 |
| `user_id` | `BIGINT NOT NULL` | 发起配对的家长 ID |
| `device_id` | `BIGINT NULL` | 若为重绑已有设备则填设备 ID，新绑设备为 NULL |
| `device_name` | `VARCHAR(64) NOT NULL` | 新设备默认名称 |
| `expires_at` | `DATETIME NOT NULL` | 过期时间（生成后 10 分钟） |
| `attempts_left` | `INT NOT NULL DEFAULT 5` | 剩余尝试次数（每次输错扣减，归零作废） |
| `created_at` | `DATETIME NOT NULL` | 创建时间 |

### 3.5 `storage_blobs`（物理文件去重与引用计数表）
| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `sha256` | `CHAR(64) PK` | 文件内容 SHA-256 摘要 |
| `storage_backend` | `ENUM('local','oss') NOT NULL` | 实际存储位置 |
| `storage_key` | `VARCHAR(255) NOT NULL` | 本地相对路径或 OSS Object Key（`blobs/<sha256>`） |
| `size_bytes` | `BIGINT NOT NULL` | 字节大小 |
| `ref_count` | `INT NOT NULL DEFAULT 1` | 被 `assets` 引用的次数 |
| `created_at` | `DATETIME NOT NULL` | 首次写入时间 |

### 3.6 `assets`（家庭素材库表）
| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `id` | `BIGINT AUTO_INCREMENT PK` | 主键 |
| `user_id` | `BIGINT NOT NULL` | 所属家长 ID |
| `sha256` | `CHAR(64) NOT NULL` | 对应 `storage_blobs.sha256` |
| `name` | `VARCHAR(260) NOT NULL` | 展示名称 / 相对路径名 |
| `kind` | `ENUM('bank','video') NOT NULL` | 素材类型 |
| `size_bytes` | `BIGINT NOT NULL` | 字节大小（计入该用户存储配额） |
| `created_at` | `DATETIME NOT NULL` | 上传时间 |
| UNIQUE | `(user_id, sha256)` | 同家庭内按内容去重 |

---

## 4. 存储双模式与配额防超卖流程

### 4.1 上传与配额事务流程（家长网页 & 孩子端同步共用）
1. 校验用户已激活且未被停用，获取 `quota_bytes` 与 `single_file_limit_bytes`。
2. 流式接收文件到临时目录，边写边计算 SHA-256 与字节数；一旦超过 `min(single_file_limit_bytes, kind_max)`（CSV 最大 2 MB，MP4 按档位 100/300/512 MB）立即中止并清理临时文件。
3. CSV 文件执行严格格式校验（支持 `汉字,拼音` 与 `题目,答案` 两种表头）。
4. 在 MySQL 事务中锁定用户行（`SELECT id FROM users WHERE id = %s FOR UPDATE`）：
   - 若该用户已存在同 `sha256` 素材：直接更新展示名称（如变化）并幂等返回成功，不重复扣配额；
   - 计算当前已用 `SUM(size_bytes)`，若 `used + size > quota_bytes`，拒绝并返回明确错误（提示剩余空间及升级扩容）；
   - 查询 `storage_blobs` 是否已存在同 `sha256`：若已存在直接 `ref_count = ref_count + 1`（跨家庭秒传去重）；若不存在则调用当前激活的 `StorageBackend.put_file()` 落盘或上传至 OSS 并插入 `storage_blobs`；
   - 插入 `assets` 记录提交事务。

### 4.2 删除与释放配额
- 家长删除某条素材时，事务内检查并自动从该家长设备的 `policy_json` 中剔除已删除素材（或阻止删除正在计划中的素材并提示，优先采用**允许删除并提示重新发布计划**），删除 `assets` 记录，将对应 `storage_blobs.ref_count - 1`；当 `ref_count <= 0` 时删除 `storage_blobs` 行并在事务提交后调用对应后端的 `delete(storage_key)` 清理物理文件。

### 4.3 下载与 OSS + CDN 加速
- 设备请求 `GET /files/<sha256>`（携带 `Authorization: Bearer <device_token>`）：
  - 校验该 `sha256` 属于该设备对应的 `user_id`（防止跨家庭越权下载）。
  - 若 `blob.storage_backend == 'local'`：直接通过 Flask `send_file(..., conditional=True)` 支持 HTTP Range 流式返回。
  - 若 `blob.storage_backend == 'oss'`：生成短时效（如 15 分钟）的 CDN 签名 URL（支持阿里云 CDN Type A 鉴权；未配置 CDN 时使用 OSS 预签名下载链接），返回 `302 Found` + `Location: <signed_url>`（同时支持可选参数 `?proxy=1` 兼容未升级 302 跳转的老版本孩子端，确保平滑过渡）。

---

## 5. 孩子端本地缓存优先与磁盘不足回退策略

对 Rust 孩子端（[src/cloud.rs](file:///h:/CodeHome_2/pinyin-break/src/cloud.rs)）做三项定向增强：
1. **支持跟随 302 跳转拉取 OSS/CDN**：
   - 设备访问业务服务器 `8766` 继续使用 TLS + `server-public.txt` 证书指纹校验（确保身份安全）；
   - 当 `/files/<id>` 返回 `302` 且 `Location` 为 `https://` 时，使用系统受信任 CA 证书建立 HTTPS 连接下载文件，下载完成后依然强制校验本地文件 **SHA-256 == id**，杜绝篡改或下载残缺。
2. **本地磁盘空间检测与自动缓存淘汰**：
   - 使用 Windows API `GetDiskFreeSpaceExW` 查询缓存目录所在磁盘的可用空间。
   - 定义安全预留阈值 `DISK_RESERVE_BYTES = 300 MB`。
   - **空间充足时（`free_bytes > file_size + 300 MB`）**：保持现有策略，将素材完整下载并永久缓存在孩子电脑本地硬盘，后续每次学习直接读本地文件，不再产生任何 CDN 流量。
   - **空间不足时**：
     1. 首先自动清理本地缓存目录中**不在当前已发布学习计划（`policy.bank` 与 `policy.videos`）内**的旧缓存文件；
     2. 在后台全量预同步 `library` 时，若剩余空间仍不足，**跳过预下载非当前计划的视频**（不阻塞同步、不报致命错误），只在真正需要播放当前章节时按需拉取；
     3. 若播放当前视频前空间依然紧张，自动清理除当前章节外的其他视频缓存后按需拉取当前这一章，若极端情况下连单章都放不下，则直接将带时效的云端视频流地址传给播放器按需在线播放，确保学习任务不中断。
3. **重打安装包并接入下载页**：
   - 保持现有 2.3 安装包兼容；更新 `src/cloud.rs` 并运行 `cargo test` 验证通过后，通过 `build.ps1` 构建新版 `assets/PinyinBreak-Setup.exe`，Web 控制台提供 `/download/setup` 一键下载。

---

## 6. 路由清单与页面设计

### 6.1 家长端与公共页面（移动端优先单栏卡片布局 + 电脑端居中容器）
- `GET /login`, `POST /login`：账号登录
- `GET /register`, `POST /register`：账号注册
- `POST /logout`：退出登录
- `GET /download/setup`：下载 Windows 孩子端安装包（若配置了 OSS/CDN 安装包地址则 302 跳转，否则由本地文件提供）
- `GET /`：家长总控台（手机/电脑自适应）：
  - 顶部状态卡：当前档位（未激活 / 基础买断 / 进阶年卡 / Plus 年卡）、到期日、已用存储/总配额进度条、卡密兑换入口；
  - 设备控制卡：设备切换（多台设备时）、在线状态与今日游戏时长、8 位配对码生成按钮、设备解绑/重命名、**立即开始学习 / 临时解锁**按钮；
  - 学习计划配置卡：游戏时长、模式（答题/视频/交替）、科目、交替任务、题库选择、视频章节勾选与排序、发布按钮；
- `GET /materials`：素材库与空间管理页（支持手机选文件上传 CSV/MP4、查看每份素材大小、删除释放空间）；
- `POST /redeem`：兑换卡密；
- `POST /devices/pair-code`：为当前家庭生成 8 位一次性配对码；
- `POST /devices/<id>/publish`：发布学习计划；
- `POST /devices/<id>/command`：发送立即学习/临时解锁指令；
- `POST /devices/<id>/delete`：解绑设备；
- `POST /assets/upload`：上传素材（含配额与单文件上限校验）；
- `POST /assets/<id>/delete`：删除素材并释放空间；
- `GET /api/status`：前端轮询当前家庭设备实时状态与素材库版本号。

### 6.2 简易管理员后台（同服务 `/admin` 路径，仅 `role='admin'` 可访问）
- `GET /admin`：概览（总用户数、已激活家庭数、在线设备数、总物理存储 vs 总逻辑存储、未使用卡密数）+ 快速生成卡密表单；
- `POST /admin/keys/generate`：批量生成 1–100 张指定类型卡密，生成后页面直接展示可一键复制文本；
- `GET /admin/keys`：卡密列表（按类型/状态筛选）与作废操作 `POST /admin/keys/<id>/revoke`；
- `GET /admin/users`：用户列表（显示档位、已用/配额、设备数、状态），支持手动调整配额或启停账号 `POST /admin/users/<id>/update`。

### 6.3 孩子端设备协议（`8766` HTTPS）
- `POST /pair`：提交 8 位配对码 → 校验有效期与次数 → 校验未超 `max_devices` → 创建/更新设备并返回 43 位 `token`；
- `POST /sync`：携带 `Bearer <token>` 上报运行状态，返回该设备的 `Policy` 与未过期的 `Command`；
- `GET /library`：返回该家庭的 `Assets` 列表；
- `POST /upload/<identity>/<encoded_name>`：孩子端本地导入素材回传至家庭素材库（受同一配额与单文件限制，超限返回 400 + 中文提示）；
- `GET /files/<identity>`：按存储后端流式返回本地文件或 302 跳转至签名 OSS/CDN 链接。

---

## 7. 安全边界与错误处理

- **鉴权与会话**：密码使用 `scrypt`；Flask Session Cookie 设置 `HttpOnly=True`, `SameSite='Lax'`（启用 HTTPS 时 `Secure=True`）；所有 Web 表单 POST 必须校验每会话 CSRF Token。
- **数据隔离**：所有设备、素材、策略查询必须同时带上 `user_id = current_user.id` 或通过设备 `token` 反查得到的 `device.user_id`，严禁仅凭自增 ID 跨用户越权读写。
- **管理员初始化**：通过环境变量 `ADMIN_USERNAME` / `ADMIN_PASSWORD` 在首次启动时创建管理员账号（不提供硬编码默认弱密码，未配置时拒绝创建默认管理员并给出日志提示）。
- **错误提示**：所有业务校验失败（配额满、单文件超限、卡密无效/已用、设备数达上限）返回明确中文提示，不暴露数据库堆栈。

---

## 8. 测试与验证计划

1. **后端全链路自动化测试**（`saas/test_saas.py`，使用真实本地 MySQL 测试库 + 临时本地存储目录 + Mock OSS 客户端）：
   - 注册/登录/CSRF 拦截/越权拦截（普通用户访问 `/admin` 必须 403）；
   - 管理员批量生成 4 类卡密、兑换激活、重复兑换防双花、作废卡密拒兑；
   - 配额边界测试：基础 500 MB + 100 MB 单文件上限拦截、跨家庭同内容去重（`ref_count` 增减与归零删物理文件）、删除素材后配额恢复、年卡到期降级保留素材但拦截新上传；
   - 设备多租户配对、超设备数限制拦截、双家庭设备隔离（A 家庭设备无法下载 B 家庭素材）、`/sync` + `/library` + `/upload` + `/files` 全流程；
   - `OssStorage` 单元测试（验证 `put_file` / CDN Type A 签名 URL / OSS 预签名回退 / 302 响应 / `delete`）。
2. **Rust 孩子端测试**（`cargo test`）：
   - 覆盖 302 重定向下载校验、磁盘空间不足时的缓存淘汰逻辑以及现有全套回归测试。
3. **本机实测与部署指引**：
   - 提供 `.env.example`、`pinyin-break-saas.service`、以及一键本地启动/部署文档，确保能立即部署到 `8.138.196.29` 并用手机/电脑打开控制台给孩子配对使用。
