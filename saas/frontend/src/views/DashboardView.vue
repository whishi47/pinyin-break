<template>
  <div class="page-section" v-loading="loading && !dash.loaded">
    <!-- Plan & Storage Banner -->
    <el-card :class="{ 'plan-summary': ent.active }" shadow="never">
      <div class="card-header">
        <div style="flex: 1; min-width: 260px;">
          <div style="display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-bottom: 10px;">
            <el-tag :type="ent.active ? 'success' : 'warning'" size="large" effect="dark">{{ ent.tier_label }}</el-tag>
            <el-text v-if="ent.plan_expires_at" type="info" size="small">高阶有效期至 {{ ent.plan_expires_at }}</el-text>
            <el-text v-else-if="ent.base_lifetime" type="info" size="small">基础买断永久有效</el-text>
            <el-tag v-if="ent.addon_text" type="primary" effect="plain">含扩容 {{ ent.addon_text }}</el-tag>
            <el-tag v-if="ent.expired_downgraded" type="warning">高阶已到期，已保底基础版</el-tag>
          </div>
          <template v-if="ent.active">
            <div style="display: flex; justify-content: space-between; font-size: 13px; margin-bottom: 6px;">
              <span>云端素材空间（单文件上限 {{ ent.single_file_limit_text }} · 最多 {{ ent.max_devices }} 台电脑）</span>
              <strong>{{ dash.used_text }} / {{ dash.quota_text }}</strong>
            </div>
            <el-progress :percentage="dash.usage_pct" :status="dash.usage_pct >= 90 ? 'exception' : ''" :stroke-width="10" :show-text="false" />
          </template>
        </div>
        <div style="display: flex; gap: 8px; flex-wrap: wrap; align-items: center;">
          <el-input v-if="!ent.active" v-model="redeemCode" placeholder="输入卡密立即激活" style="width: 210px;" clearable />
          <el-button v-if="!ent.active" type="primary" :loading="redeeming" @click="onRedeem">立即激活</el-button>
          <el-button type="primary" :plain="!ent.active" @click="$router.push('/billing')">
            <el-icon><ShoppingCart /></el-icon>{{ ent.active ? '升级 / 扩容套餐' : '查看套餐价格' }}
          </el-button>
        </div>
      </div>
    </el-card>

    <!-- Onboarding if not activated -->
    <el-card v-if="!ent.active" shadow="never">
      <template #header>
        <div class="card-title"><el-icon><Ticket /></el-icon>请先激活家庭控制台</div>
      </template>
      <el-alert type="info" :closable="false" style="margin-bottom: 14px;"
        title="购买基础买断卡、进阶年卡、Plus 年卡或扩容卡均一步激活账号。点击「查看套餐价格」可了解全部方案并兑换卡密。" />
      <el-button type="primary" @click="$router.push('/billing')">前往套餐与兑换页 →</el-button>
    </el-card>

    <template v-else>
      <!-- Device Status & Controls -->
      <el-card class="device-status" shadow="never">
        <template #header>
          <div class="card-header">
            <div style="display: flex; align-items: center; gap: 10px; flex-wrap: wrap;">
              <el-select v-if="dash.devices.length > 1" v-model="selectedDeviceId" style="width: 180px;" @change="loadDashboard(true)">
                <el-option v-for="d in dash.devices" :key="d.id" :label="d.name" :value="d.id" />
              </el-select>
              <span v-else class="card-title">
                <el-icon><Monitor /></el-icon>{{ dash.device_name || '连接学习端' }}
              </span>
              <el-tag v-if="dash.sync_paused" type="warning" effect="dark">素材同步已暂停</el-tag>
              <el-tag v-else-if="dash.transferring" type="primary" effect="dark">在线 · 正在同步视频素材</el-tag>
              <el-tag v-else-if="dash.online" type="success" effect="dark">在线</el-tag>
              <el-tag v-else-if="dash.latest" type="info">离线</el-tag>
              <el-tag v-else type="warning">未连接</el-tag>
              <el-text type="info" size="small">{{ dash.latest ? '上次同步 ' + dash.latest : '安装学习端后输入 8 位配对码即可连接' }}</el-text>
            </div>
            <div style="display: flex; gap: 8px; flex-wrap: wrap;">
              <el-button size="small" @click="loadDashboard(true)"><el-icon><Refresh /></el-icon>刷新状态</el-button>
              <el-button size="small" type="primary" @click="openPairDialog">
                <el-icon><Link /></el-icon>{{ dash.device_id ? '配对 / 管理设备' : '配对学习端' }}
              </el-button>
            </div>
          </div>
        </template>

        <el-row class="device-metrics" :gutter="12" style="margin-bottom: 16px;">
          <el-col :xs="12" :sm="6">
            <el-statistic title="今日游戏用时" :value="fmtDuration(dash.status?.Today)" />
          </el-col>
          <el-col :xs="12" :sm="6">
            <el-statistic title="本轮已用" :value="fmtDuration(dash.status?.Round)" />
            <el-text v-if="dash.status?.Round > (dash.status?.Today || 0)" type="info" size="small">含跨天未满一轮累计</el-text>
          </el-col>
          <el-col :xs="12" :sm="6">
            <el-statistic title="当前任务" :value="dash.online ? (lessonMap[dash.status?.Lesson] || '暂无任务') : '—'" />
          </el-col>
          <el-col :xs="12" :sm="6">
            <el-statistic title="当前游戏" :value="dash.status?.Game || '等待连接'" />
            <div v-if="dash.online && dash.status?.Timing" style="margin-top: 4px;">
              <el-tag v-if="dash.status.Timing === 'playing'" type="success" size="small">正在计时中</el-tag>
              <el-tooltip
                v-else-if="dash.status.Timing === 'idle'"
                content="游戏窗口当前未处于前台。如果孩子已进入牌桌/对局却一直显示此状态，请在孩子电脑打开对局后使用「从窗口选择」重新绑定对局窗口。"
                placement="top"
              >
                <el-tag type="info" size="small" style="cursor: help;">等待游戏进入前台</el-tag>
              </el-tooltip>
              <el-tag v-else-if="dash.status.Timing === 'disabled'" type="danger" size="small">计时已关闭</el-tag>
            </div>
          </el-col>
        </el-row>

        <el-alert v-if="dash.transferring && !dash.sync_paused" type="info" show-icon :closable="false" style="margin-bottom: 14px;"
          title="孩子电脑正在后台拉取视频素材到本地磁盘缓存；如果此时需要立刻释放带宽或优先响应远程指令，可点击下方「暂停素材同步」。" />

        <!-- Real-time Active App & Remote Process Watchlist -->
        <div v-if="dash.device_id" class="live-apps-panel">
          <div class="live-app-header">
            <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap; min-width: 0;">
              <el-text type="info" size="small">孩子当前屏幕程序：</el-text>
              <template v-if="dash.online && dash.status?.ActiveApp">
                <strong style="font-size: 13px; color: #163b3b;">{{ dash.status.ActiveApp }}</strong>
                <el-text v-if="dash.status.ActiveTitle" type="info" size="small" style="max-width: 240px;" truncated>
                  （{{ dash.status.ActiveTitle }}）
                </el-text>
                <el-tag v-if="dash.status.Timing === 'playing'" type="success" size="small">游戏计时中</el-tag>
                <el-tag v-else-if="isPathWatched(dash.status.ActivePath)" type="warning" size="small">已在监测列表</el-tag>
                <el-tag v-else type="info" size="small">未监测</el-tag>
              </template>
              <el-text v-else type="info" size="small">{{ dash.online ? '桌面或空闲状态' : '设备离线，上线后自动显示' }}</el-text>
            </div>
            <div style="display: flex; gap: 6px; flex-wrap: wrap; align-items: center;">
              <el-button
                v-if="dash.online && dash.status?.ActivePath && !isPathWatched(dash.status.ActivePath)"
                size="small"
                type="primary"
                plain
                :loading="sendingCmd === 'add_game:' + dash.status.ActivePath"
                @click="toggleWatchGame(dash.status.ActivePath, true)"
              >
                加入游戏监测
              </el-button>
              <el-button
                v-else-if="dash.online && dash.status?.ActivePath && isPathWatched(dash.status.ActivePath)"
                size="small"
                type="danger"
                plain
                :loading="sendingCmd === 'remove_game:' + dash.status.ActivePath"
                @click="toggleWatchGame(dash.status.ActivePath, false)"
              >
                移出监测
              </el-button>
              <el-button size="small" @click="showAppsPanel = !showAppsPanel">
                {{ showAppsPanel ? '收起程序列表' : `调控运行程序 (${openApps.length})` }}
              </el-button>
            </div>
          </div>

          <div v-if="watchedGames.length" style="display: flex; align-items: center; gap: 6px; flex-wrap: wrap; margin-top: 8px;">
            <el-text type="info" size="small">已监测游戏：</el-text>
            <el-tooltip v-for="p in watchedGames" :key="p" :content="p" placement="top">
              <el-tag size="small" type="success" closable @close="toggleWatchGame(p, false)">
                {{ baseExeName(p) }}
              </el-tag>
            </el-tooltip>
          </div>

          <div v-if="showAppsPanel" style="margin-top: 10px; padding-top: 10px; border-top: 1px dashed #dce8e6;">
            <div v-if="!dash.online || !openApps.length" style="font-size: 13px; color: #909399;">
              {{ dash.online ? '孩子电脑当前未检测到可调控的桌面窗口（请确认学习端已升级到 v3.0.6+）。' : '设备当前离线。' }}
            </div>
            <div v-else style="display: flex; flex-direction: column; gap: 6px;">
              <div v-for="app in openApps" :key="app.Path" class="open-app-row">
                <div style="min-width: 0; flex: 1;">
                  <div style="display: flex; align-items: center; gap: 6px; flex-wrap: wrap;">
                    <strong style="font-size: 13px;">{{ app.Name }}</strong>
                    <el-tag v-if="isPathWatched(app.Path)" size="small" type="success">已监测</el-tag>
                    <el-tag v-if="dash.status?.ActivePath && app.Path.toLowerCase() === dash.status.ActivePath.toLowerCase()" size="small" type="primary" effect="plain">当前前台</el-tag>
                  </div>
                  <div style="font-size: 12px; color: #64748b; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;" :title="app.Title + ' · ' + app.Path">
                    {{ app.Title || app.Path }}
                  </div>
                </div>
                <el-button
                  v-if="!isPathWatched(app.Path)"
                  size="small"
                  type="primary"
                  plain
                  :loading="sendingCmd === 'add_game:' + app.Path"
                  @click="toggleWatchGame(app.Path, true)"
                >
                  加入监测
                </el-button>
                <el-button
                  v-else
                  size="small"
                  type="danger"
                  plain
                  :loading="sendingCmd === 'remove_game:' + app.Path"
                  @click="toggleWatchGame(app.Path, false)"
                >
                  移出监测
                </el-button>
              </div>
            </div>
          </div>
        </div>

        <div v-if="dash.device_id" style="display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; padding-top: 12px; border-top: 1px solid #f0f2f5;">
          <div class="quick-actions" style="display: flex; gap: 10px; flex-wrap: wrap;">
            <el-button type="success" :loading="sendingCmd === 'start'" @click="sendCommand('start')">
              <el-icon><VideoPlay /></el-icon>立即开始学习
            </el-button>
            <el-button type="warning" plain :loading="sendingCmd === 'release'" @click="sendCommand('release')">
              <el-icon><Unlock /></el-icon>结束本轮学习
            </el-button>
            <el-button type="info" plain :loading="sendingCmd === 'reset_round' || sendingCmd === 'reset_today'" @click="resetDialog = true">
              <el-icon><RefreshLeft /></el-icon>重置计时
            </el-button>
            <el-button
              :type="dash.sync_paused ? 'primary' : 'danger'"
              plain
              :loading="togglingSync"
              @click="toggleSyncPause"
            >
              <el-icon><VideoPause v-if="!dash.sync_paused" /><RefreshRight v-else /></el-icon>
              {{ dash.sync_paused ? '恢复素材同步' : '暂停素材同步' }}
            </el-button>
          </div>
          <el-text type="info" size="small">{{ dash.receipt }}</el-text>
        </div>
      </el-card>

      <!-- Study Plan Settings with Presets -->
      <el-card shadow="never">
        <template #header>
          <div class="card-header">
            <span class="card-title"><el-icon><EditPen /></el-icon>学习计划设置</span>
            <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
              <el-tag :type="planDirty ? 'warning' : (dash.sync === '已同步' ? 'success' : 'info')">
                {{ planDirty ? '待发布' : dash.sync }}
              </el-tag>
              <el-button v-if="dash.device_id" size="small" plain @click="onSavePreset">存为快捷预设</el-button>
              <el-button type="primary" size="small" plain @click="$router.push('/materials')">上传 / 管理素材</el-button>
            </div>
          </div>
        </template>

        <!-- Saved Presets Bar -->
        <div v-if="dash.device_id && presets.length" style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 14px; padding: 10px 12px; background: #f8fafc; border-radius: 8px;">
          <el-text type="info" size="small">快捷预设（点击一键套用）：</el-text>
          <el-tag
            v-for="p in presets"
            :key="p.id"
            closable
            effect="light"
            style="cursor: pointer;"
            @click="applyPreset(p)"
            @close="deletePreset(p)"
          >
            {{ p.name }}
          </el-tag>
        </div>

        <el-empty v-if="!dash.device_id" description="请先点击上方「配对学习端」完成配对，再发布学习计划" />

        <el-form v-else :model="planForm" label-position="top">
          <el-form-item label="游戏时间到后执行">
            <el-radio-group v-model="planForm.mode" @change="planDirty = true">
              <el-radio-button value="Typing">答题练习</el-radio-button>
              <el-radio-button value="Video">看视频</el-radio-button>
              <el-radio-button value="Alternating">答题与视频交替</el-radio-button>
            </el-radio-group>
          </el-form-item>

          <el-form-item v-if="planForm.mode === 'Alternating'" label="交替练习内容（至少勾选 2 项）">
            <el-checkbox-group v-model="planForm.tasks" @change="planDirty = true">
              <el-checkbox value="Pinyin">中文拼音</el-checkbox>
              <el-checkbox value="Math">数学</el-checkbox>
              <el-checkbox value="English">英语</el-checkbox>
              <el-checkbox value="General">通用问答</el-checkbox>
              <el-checkbox value="WorkBuddy">AI 启蒙</el-checkbox>
              <el-checkbox value="Video">视频章节</el-checkbox>
            </el-checkbox-group>
          </el-form-item>

          <el-row :gutter="16">
            <el-col :xs="24" :sm="12">
              <el-form-item label="每轮游戏时间（分钟）">
                <el-input-number v-model="planForm.minutes" :min="1" :max="240" :step="5" @change="planDirty = true" />
              </el-form-item>
            </el-col>
            <el-col v-if="planForm.mode !== 'Video'" :xs="24" :sm="12">
              <el-form-item label="每轮练习量（字/题）">
                <el-input-number v-model="planForm.practice" :min="6" :max="96" :step="6" @change="planDirty = true" />
              </el-form-item>
            </el-col>
          </el-row>

          <el-row v-if="planForm.mode !== 'Video'" :gutter="16">
            <el-col :xs="24" :sm="12">
              <el-form-item label="学习科目">
                <el-select v-model="planForm.subject" style="width: 100%;" @change="onSubjectChange">
                  <el-option v-for="s in subjects" :key="s.id" :label="s.label" :value="s.id" />
                </el-select>
              </el-form-item>
            </el-col>
            <el-col :xs="24" :sm="12">
              <el-form-item label="学习题库">
                <el-select v-model="planForm.bank" style="width: 100%;" :disabled="planForm.subject === 'WorkBuddy'" @change="planDirty = true">
                  <el-option label="内置题库 · 随机抽题" value="" />
                  <el-option v-for="b in bankAssets" :key="b.sha256" :label="`${b.name} (${b.size_text})`" :value="b.sha256" />
                </el-select>
              </el-form-item>
            </el-col>
          </el-row>

          <el-form-item v-if="needsVideo" label="视频章节（勾选参与播放，可上下调整顺序）">
            <div v-if="videoOrderList.length === 0" style="color: #909399; font-size: 13px;">
              暂未上传 MP4 视频，请先前往「学习素材库」上传单个视频或 ZIP 压缩包。
            </div>
            <div v-else class="chapter-list-wrap">
              <div v-for="(v, idx) in videoOrderList" :key="v.sha256" class="chapter-row">
                <el-checkbox
                  :model-value="planForm.video.includes(v.sha256)"
                  @change="(checked) => toggleVideo(v.sha256, checked)"
                >
                  <span>{{ v.name }}</span>
                  <el-text type="info" size="small" style="margin-left: 6px;">({{ v.size_text }})</el-text>
                </el-checkbox>
                <div style="display: flex; gap: 4px;">
                  <el-button size="small" :disabled="idx === 0" @click="moveVideo(idx, -1)">↑</el-button>
                  <el-button size="small" :disabled="idx === videoOrderList.length - 1" @click="moveVideo(idx, 1)">↓</el-button>
                </div>
              </div>
            </div>
          </el-form-item>

          <el-button type="primary" size="large" :loading="publishing" @click="onPublish">
            <el-icon><Check /></el-icon>发布学习计划
          </el-button>
        </el-form>
      </el-card>

      <!-- Usage Stats + Recent Operation Logs -->
      <el-row :gutter="16">
        <el-col :xs="24" :lg="13" style="margin-bottom: 14px;">
          <el-card shadow="never" style="height: 100%;">
            <template #header>
              <div class="card-header">
                <span class="card-title"><el-icon><Histogram /></el-icon>游戏时长与学习统计</span>
                <el-radio-group v-model="usageDays" size="small" @change="loadUsage">
                  <el-radio-button :value="7">近 7 天</el-radio-button>
                  <el-radio-button :value="30">近 30 天</el-radio-button>
                </el-radio-group>
              </div>
            </template>
            <div class="bar-chart">
              <div v-for="d in usageHistory" :key="d.date" class="bar-col">
                <el-tooltip :content="`${d.date}：游戏 ${d.game_minutes} 分钟 · 学习 ${d.lesson_count} 次`" placement="top">
                  <div class="bar-track">
                    <div class="bar-fill" :style="{ height: barHeight(d.game_minutes) }"></div>
                  </div>
                </el-tooltip>
                <div class="bar-val">{{ d.game_minutes > 0 ? d.game_minutes + 'm' : '' }}</div>
                <div class="bar-label">{{ d.label }}</div>
              </div>
            </div>
          </el-card>
        </el-col>

        <el-col :xs="24" :lg="11" style="margin-bottom: 14px;">
          <el-card shadow="never" style="height: 100%;">
            <template #header>
              <div class="card-header">
                <span class="card-title"><el-icon><List /></el-icon>最近操作记录</span>
                <el-button type="primary" link size="small" @click="$router.push('/logs')">查看全部 →</el-button>
              </div>
            </template>
            <el-empty v-if="!dash.recent_logs.length" description="暂无操作记录" :image-size="60" />
            <el-timeline v-else style="padding-left: 4px;">
              <el-timeline-item
                v-for="item in dash.recent_logs"
                :key="item.id"
                :timestamp="item.created_at"
                placement="top"
                size="normal"
              >
                <div style="font-size: 13px;">{{ item.summary }}</div>
              </el-timeline-item>
            </el-timeline>
          </el-card>
        </el-col>
      </el-row>
    </template>

    <!-- Reset Game Timer Dialog -->
    <el-dialog v-model="resetDialog" title="重置游戏计时" width="min(460px, 94vw)">
      <div style="margin-bottom: 14px; font-size: 14px; color: #606266;">
        当前记录：今日游戏用时 <strong>{{ fmtDuration(dash.status?.Today) }}</strong>，本轮已用 <strong>{{ fmtDuration(dash.status?.Round) }}</strong>。
      </div>
      <div style="display: flex; flex-direction: column; gap: 10px;">
        <el-button
          type="primary"
          plain
          :loading="sendingCmd === 'reset_round'"
          style="margin: 0; height: auto; padding: 12px 16px; white-space: normal; text-align: left;"
          @click="sendResetCommand('reset_round')"
        >
          仅重置本轮计时（清零本轮已用时间，保留今日累计统计）
        </el-button>
        <el-button
          type="danger"
          plain
          :loading="sendingCmd === 'reset_today'"
          style="margin: 0; height: auto; padding: 12px 16px; white-space: normal; text-align: left;"
          @click="sendResetCommand('reset_today')"
        >
          重置今日与本轮计时（同时清零今日游戏时长与本轮已用）
        </el-button>
      </div>
      <template #footer>
        <el-button @click="resetDialog = false">取消</el-button>
      </template>
    </el-dialog>

    <!-- Pair & Device Management Dialog -->
    <el-dialog v-model="pairDialog" title="连接与管理孩子电脑" width="min(520px, 94vw)">
      <el-form label-position="top">
        <el-form-item label="设备名称">
          <div style="display: flex; gap: 8px; width: 100%;">
            <el-input v-model="pairDeviceName" placeholder="例如：客厅电脑" />
            <el-button v-if="dash.device_id" @click="onRenameDevice">保存改名</el-button>
          </div>
        </el-form-item>
      </el-form>

      <div style="display: flex; gap: 8px; flex-wrap: wrap;">
        <el-button v-if="dash.devices.length < ent.max_devices" type="primary" :loading="issuingCode" @click="issuePairCode(false)">
          生成新设备 8 位配对码
        </el-button>
        <el-button v-if="dash.device_id" type="warning" plain :loading="issuingCode" @click="issuePairCode(true)">
          重新配对当前设备
        </el-button>
      </div>

      <div class="pin-code-display">{{ formattedPairCode }}</div>
      <div style="text-align: center; font-size: 13px; color: #606266;">{{ pairHint }}</div>

      <template #footer>
        <div style="display: flex; justify-content: space-between; width: 100%;">
          <el-button v-if="dash.device_id" type="danger" plain @click="onDeleteDevice">解绑当前设备</el-button>
          <span v-else></span>
          <el-button @click="pairDialog = false">关闭</el-button>
        </div>
      </template>
    </el-dialog>
  </div>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, reactive, ref } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { apiRequest, authState, refreshMe } from '../api'

const loading = ref(false)
const redeeming = ref(false)
const redeemCode = ref('')
const publishing = ref(false)
const sendingCmd = ref('')
const togglingSync = ref(false)
const selectedDeviceId = ref(null)
const planDirty = ref(false)
const usageDays = ref(7)
const usageHistory = ref([])
const presets = ref([])

const pairDialog = ref(false)
const resetDialog = ref(false)
const showAppsPanel = ref(false)
const pairDeviceName = ref('孩子的电脑')
const issuingCode = ref(false)
const pairCode = ref('')
const pairHint = ref('点击上方按钮生成 8 位数字配对码，在孩子电脑的「设备配对与安全」输入即可（10 分钟有效）。')
let pairCountdownTimer = null
let pollTimer = null

const lessonMap = { Typing: '答题练习', Video: '看视频', Choice: 'AI 阅读答题', None: '暂无任务' }

const dash = reactive({
  loaded: false,
  devices: [],
  device_id: null,
  device_name: '',
  sync_paused: false,
  online: false,
  transferring: false,
  latest: '',
  status: {},
  receipt: '',
  sync: '未配对',
  policy: {},
  used_text: '0 MB',
  quota_text: '0 MB',
  usage_pct: 0,
  assets: [],
  recent_logs: [],
})

const planForm = reactive({
  mode: 'Typing',
  minutes: 30,
  practice: 24,
  subject: 'Pinyin',
  bank: '',
  tasks: ['Pinyin', 'Video'],
  video: [],
})

const videoOrderList = ref([])

const ent = computed(() => authState.user?.entitlement || { active: false, tier_label: '未激活', max_devices: 0 })
const subjects = computed(() => authState.meta.subjects || [
  { id: 'Pinyin', label: '中文拼音' },
  { id: 'Math', label: '数学' },
  { id: 'English', label: '英语' },
  { id: 'General', label: '通用问答' },
  { id: 'WorkBuddy', label: 'AI 启蒙' },
])
const bankAssets = computed(() => dash.assets.filter((a) => a.kind === 'bank'))
const watchedGames = computed(() => Array.isArray(dash.status?.WatchedGames) ? dash.status.WatchedGames : [])
const openApps = computed(() => Array.isArray(dash.status?.OpenApps) ? dash.status.OpenApps : [])
const needsVideo = computed(() => planForm.mode === 'Video' || (planForm.mode === 'Alternating' && planForm.tasks.includes('Video')))
const formattedPairCode = computed(() => (pairCode.value ? `${pairCode.value.slice(0, 4)} ${pairCode.value.slice(4)}` : '•••• ••••'))

function fmtDuration(sec) {
  if (sec == null) return '—'
  return `${Math.floor(sec / 60)} 分 ${sec % 60} 秒`
}

function barHeight(minutes) {
  const maxVal = Math.max(30, ...usageHistory.value.map((d) => d.game_minutes || 0))
  const pct = Math.min(100, Math.round(((minutes || 0) / maxVal) * 100))
  return `${Math.max(minutes > 0 ? 8 : 2, pct)}%`
}

function hydratePlanFromPolicy(policy, assets) {
  if (planDirty.value) return
  const videos = assets.filter((a) => a.kind === 'video')
  videoOrderList.value = videos
  planForm.mode = policy?.Mode || 'Typing'
  planForm.minutes = policy?.Minutes || 30
  planForm.practice = policy?.PracticeLength || 24
  planForm.subject = policy?.Subject || 'Pinyin'
  planForm.bank = policy?.Bank || ''
  planForm.tasks = policy?.Tasks?.length ? [...policy.Tasks] : [planForm.subject, 'Video']
  planForm.video = policy?.Videos?.length ? [...policy.Videos] : []
}

async function loadDashboard(manual = false) {
  if (manual) loading.value = true
  try {
    const q = selectedDeviceId.value ? `?device=${selectedDeviceId.value}` : ''
    const data = await apiRequest(`/api/v1/dashboard${q}`)
    dash.loaded = true
    dash.devices = data.devices || []
    dash.device_id = data.device_id
    dash.device_name = data.device_name
    dash.sync_paused = !!data.sync_paused
    if (data.device_id) selectedDeviceId.value = data.device_id
    dash.online = data.online
    dash.transferring = data.transferring
    dash.latest = data.latest
    dash.status = data.status || {}
    dash.receipt = data.receipt || ''
    dash.sync = data.sync
    dash.policy = data.policy || {}
    dash.used_text = data.used_text
    dash.quota_text = data.quota_text
    dash.usage_pct = data.usage_pct
    dash.assets = data.assets || []
    dash.recent_logs = data.recent_logs || []
    if (usageDays.value === 7 && data.usage_history) {
      usageHistory.value = data.usage_history
    } else if (manual && data.device_id) {
      loadUsage()
    }
    hydratePlanFromPolicy(dash.policy, dash.assets)
    if (manual) ElMessage.success('已刷新最新设备状态')
  } catch (err) {
    if (manual) ElMessage.error(err.message)
  } finally {
    loading.value = false
  }
}

async function loadUsage() {
  if (!dash.device_id) return
  try {
    const res = await apiRequest(`/api/v1/devices/${dash.device_id}/usage?days=${usageDays.value}`)
    usageHistory.value = res.items || []
  } catch (err) {
    ElMessage.error(err.message)
  }
}

async function loadPresets() {
  try {
    const res = await apiRequest('/api/v1/presets')
    presets.value = res.items || []
  } catch {
    // ignore
  }
}

async function onSavePreset() {
  try {
    const { value } = await ElMessageBox.prompt('给这套学习计划起个名字（例如：平时模式、周末模式）', '保存快捷预设', {
      confirmButtonText: '保存',
      cancelButtonText: '取消',
      inputPattern: /^.{1,32}$/,
      inputErrorMessage: '请输入 1–32 个字符的预设名称',
    })
    const orderedVideos = videoOrderList.value
      .map((v) => v.sha256)
      .filter((sha) => planForm.video.includes(sha))
    const res = await apiRequest('/api/v1/presets', {
      method: 'POST',
      body: {
        name: value.trim(),
        policy: {
          mode: planForm.mode,
          minutes: planForm.minutes,
          practice: planForm.practice,
          subject: planForm.subject,
          bank: planForm.bank,
          tasks: [...planForm.tasks],
          video: orderedVideos,
        },
      },
    })
    ElMessage.success(res.message)
    await loadPresets()
    await loadDashboard(false)
  } catch (err) {
    if (err !== 'cancel') ElMessage.error(err.message || '保存失败')
  }
}

function applyPreset(preset) {
  const p = preset.policy || {}
  planForm.mode = p.mode || 'Typing'
  planForm.minutes = p.minutes || 30
  planForm.practice = p.practice || 24
  planForm.subject = p.subject || 'Pinyin'
  planForm.bank = p.bank || ''
  planForm.tasks = Array.isArray(p.tasks) ? [...p.tasks] : ['Pinyin', 'Video']
  planForm.video = Array.isArray(p.video) ? [...p.video] : []
  planDirty.value = true
  ElMessage.success(`已套用预设「${preset.name}」，点击下方「发布学习计划」即可下发。`)
}

async function deletePreset(preset) {
  try {
    await apiRequest(`/api/v1/presets/${preset.id}`, { method: 'DELETE' })
    ElMessage.success('已删除预设')
    await loadPresets()
  } catch (err) {
    ElMessage.error(err.message)
  }
}

async function toggleSyncPause() {
  if (!dash.device_id) return
  const nextPaused = !dash.sync_paused
  if (nextPaused) {
    try {
      await ElMessageBox.confirm(
        '中断后将立即停止当前向孩子电脑传输的视频流，并暂停后台素材同步（远程指令和游戏计时不受影响）。确认暂停？',
        '中断 / 暂停素材同步',
        { type: 'warning', confirmButtonText: '确认中断', cancelButtonText: '取消' }
      )
    } catch {
      return
    }
  }
  togglingSync.value = true
  try {
    const res = await apiRequest(`/api/v1/devices/${dash.device_id}/sync-pause`, {
      method: 'POST',
      body: { paused: nextPaused },
    })
    ElMessage.success(res.message)
    await loadDashboard(false)
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    togglingSync.value = false
  }
}

async function onRedeem() {
  if (!redeemCode.value.trim()) {
    ElMessage.warning('请输入卡密')
    return
  }
  redeeming.value = true
  try {
    const res = await apiRequest('/api/v1/redeem', {
      method: 'POST',
      body: { code: redeemCode.value.trim() },
    })
    ElMessage.success(res.message)
    redeemCode.value = ''
    await loadDashboard(false)
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    redeeming.value = false
  }
}

function onSubjectChange() {
  if (planForm.subject === 'WorkBuddy') planForm.bank = ''
  planDirty.value = true
}

function toggleVideo(sha, checked) {
  if (checked && !planForm.video.includes(sha)) {
    planForm.video.push(sha)
  } else if (!checked) {
    planForm.video = planForm.video.filter((x) => x !== sha)
  }
  planDirty.value = true
}

function moveVideo(index, delta) {
  const target = index + delta
  if (target < 0 || target >= videoOrderList.value.length) return
  const arr = [...videoOrderList.value]
  ;[arr[index], arr[target]] = [arr[target], arr[index]]
  videoOrderList.value = arr
  planDirty.value = true
}

async function onPublish() {
  if (!dash.device_id) return
  const orderedSelectedVideos = videoOrderList.value
    .map((v) => v.sha256)
    .filter((sha) => planForm.video.includes(sha))

  publishing.value = true
  try {
    const res = await apiRequest(`/api/v1/devices/${dash.device_id}/publish`, {
      method: 'POST',
      body: {
        minutes: planForm.minutes,
        practice: planForm.practice,
        mode: planForm.mode,
        subject: planForm.subject,
        bank: planForm.bank,
        tasks: planForm.tasks,
        tasks_configured: '1',
        video: orderedSelectedVideos,
      },
    })
    planDirty.value = false
    ElMessage.success(res.message)
    await loadDashboard(false)
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    publishing.value = false
  }
}

async function sendCommand(action) {
  if (!dash.device_id) return
  const tip = action === 'start'
    ? '学习端收到指令后会立即进入全屏学习，确认发送吗？'
    : '确认结束本轮学习并重新开始本轮游戏计时吗？'
  try {
    await ElMessageBox.confirm(tip, '发送远程指令', { type: 'warning', confirmButtonText: '确认发送', cancelButtonText: '取消' })
  } catch {
    return
  }
  sendingCmd.value = action
  try {
    const res = await apiRequest(`/api/v1/devices/${dash.device_id}/command`, {
      method: 'POST',
      body: { action },
    })
    ElMessage.success(res.message)
    await loadDashboard(false)
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    sendingCmd.value = ''
  }
}

function baseExeName(path) {
  if (!path) return ''
  return path.replace(/\\/g, '/').split('/').pop() || path
}

function isPathWatched(path) {
  if (!path) return false
  const target = path.toLowerCase()
  return watchedGames.value.some((p) => p.toLowerCase() === target)
}

async function toggleWatchGame(path, add) {
  if (!dash.device_id || !path) return
  const action = add ? 'add_game' : 'remove_game'
  const key = `${action}:${path}`
  sendingCmd.value = key
  try {
    const res = await apiRequest(`/api/v1/devices/${dash.device_id}/command`, {
      method: 'POST',
      body: { action, target: path },
    })
    ElMessage.success(res.message)
    await loadDashboard(false)
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    sendingCmd.value = ''
  }
}

async function sendResetCommand(action) {
  if (!dash.device_id) return
  sendingCmd.value = action
  try {
    const res = await apiRequest(`/api/v1/devices/${dash.device_id}/command`, {
      method: 'POST',
      body: { action },
    })
    resetDialog.value = false
    ElMessage.success(res.message)
    await loadDashboard(false)
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    sendingCmd.value = ''
  }
}

function openPairDialog() {
  pairDeviceName.value = dash.device_name || '孩子的电脑'
  pairDialog.value = true
}

async function issuePairCode(rebind) {
  clearInterval(pairCountdownTimer)
  issuingCode.value = true
  try {
    const res = await apiRequest('/api/v1/devices/pair-code', {
      method: 'POST',
      body: {
        device_id: rebind ? dash.device_id : null,
        device_name: pairDeviceName.value.trim() || '孩子的电脑',
      },
    })
    pairCode.value = res.code
    const deadline = Date.now() + res.seconds * 1000
    const tick = () => {
      const left = Math.ceil((deadline - Date.now()) / 1000)
      if (left <= 0) {
        clearInterval(pairCountdownTimer)
        pairCode.value = ''
        pairHint.value = '配对码已过期，请重新生成。'
        return
      }
      pairHint.value = `有效倒计时 ${Math.floor(left / 60)}:${String(left % 60).padStart(2, '0')}，仅可使用一次。`
    }
    tick()
    pairCountdownTimer = setInterval(tick, 1000)
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    issuingCode.value = false
  }
}

async function onRenameDevice() {
  if (!dash.device_id || !pairDeviceName.value.trim()) return
  try {
    const res = await apiRequest(`/api/v1/devices/${dash.device_id}/rename`, {
      method: 'POST',
      body: { name: pairDeviceName.value.trim() },
    })
    ElMessage.success(res.message)
    await loadDashboard(false)
  } catch (err) {
    ElMessage.error(err.message)
  }
}

async function onDeleteDevice() {
  if (!dash.device_id) return
  try {
    await ElMessageBox.confirm('解绑后该电脑将停止同步，确定解绑？', '解绑设备', { type: 'error' })
    const res = await apiRequest(`/api/v1/devices/${dash.device_id}`, { method: 'DELETE' })
    ElMessage.success(res.message)
    selectedDeviceId.value = null
    pairDialog.value = false
    await loadDashboard(false)
  } catch (err) {
    if (err !== 'cancel') ElMessage.error(err.message || '操作失败')
  }
}

let closed = false
onMounted(async () => {
  await refreshMe()
  // 切换页面后不再启动后台轮询。
  if (closed || !authState.authenticated) return
  await loadDashboard(false)
  if (closed) return
  await loadPresets()
  if (closed) return
  pollTimer = setInterval(() => {
    if (!document.hidden && ent.value.active) loadDashboard(false)
  }, 5000)
})

onBeforeUnmount(() => {
  closed = true
  clearInterval(pollTimer)
  clearInterval(pairCountdownTimer)
})
</script>

<style scoped>
.bar-chart {
  display: flex;
  align-items: flex-end;
  gap: 6px;
  height: 185px;
  padding: 12px 4px 4px;
  overflow-x: auto;
}
.bar-col {
  flex: 1 0 28px;
  display: flex;
  flex-direction: column;
  align-items: center;
  height: 100%;
  justify-content: flex-end;
}
.bar-track {
  width: 100%;
  max-width: 28px;
  height: 130px;
  background: #f1f5f9;
  border-radius: 6px;
  display: flex;
  align-items: flex-end;
  overflow: hidden;
}
.bar-fill {
  width: 100%;
  background: linear-gradient(180deg, #409eff, #1677ff);
  border-radius: 6px 6px 0 0;
  transition: height 0.3s;
}
.bar-val {
  font-size: 11px;
  color: #409eff;
  height: 16px;
  margin-top: 2px;
}
.bar-label {
  font-size: 11px;
  color: #64748b;
  white-space: nowrap;
}
.live-apps-panel {
  margin-bottom: 14px;
  padding: 10px 12px;
  border-radius: 10px;
  background: #f8fbfa;
  border: 1px solid #e4efec;
}
.live-app-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}
.open-app-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 10px;
  border-radius: 8px;
  background: #ffffff;
  border: 1px solid #eef2f6;
}
</style>
