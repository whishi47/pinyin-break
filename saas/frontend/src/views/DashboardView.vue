<template>
  <div class="page-section" v-loading="loading && !dash.loaded">
    <!-- Plan & Storage Banner -->
    <el-card shadow="never">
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
        <div style="display: flex; gap: 8px; flex-wrap: wrap;">
          <el-input v-model="redeemCode" placeholder="输入卡密激活 / 升级扩容" style="width: 220px;" clearable />
          <el-button type="primary" :loading="redeeming" @click="onRedeem">
            {{ ent.active ? '升级 / 扩容' : '立即激活' }}
          </el-button>
        </div>
      </div>
    </el-card>

    <!-- Onboarding if not activated -->
    <el-card v-if="!ent.active" shadow="never">
      <template #header>
        <div class="card-title"><el-icon><Ticket /></el-icon>请先输入卡密激活家庭控制台</div>
      </template>
      <el-alert type="info" :closable="false" style="margin-bottom: 16px;"
        title="购买进阶版 / Plus 版 / 空间扩容卡均自动包含基础版永久买断权益，直接输入卡密一步激活即可。" />
      <el-row :gutter="16">
        <el-col :xs="24" :sm="8">
          <el-card shadow="hover">
            <h3 style="margin-top:0;">基础版（买断）</h3>
            <p style="color:#409eff; font-weight:700;">永久有效</p>
            <p style="font-size:13px; color:#606266;">500 MB 云存储 · 单文件 100 MB · 1 台电脑 · 全部内置题库与 AI 启蒙课程</p>
          </el-card>
        </el-col>
        <el-col :xs="24" :sm="8">
          <el-card shadow="hover">
            <h3 style="margin-top:0;">进阶版（年卡）</h3>
            <p style="color:#409eff; font-weight:700;">含基础永久 + 2 GB / 年</p>
            <p style="font-size:13px; color:#606266;">2 GB 云存储 · 单文件 300 MB · 2 台电脑 · 到期自动保底基础版</p>
          </el-card>
        </el-col>
        <el-col :xs="24" :sm="8">
          <el-card shadow="hover">
            <h3 style="margin-top:0;">Plus 版（年卡）</h3>
            <p style="color:#409eff; font-weight:700;">含基础永久 + 10 GB / 年</p>
            <p style="font-size:13px; color:#606266;">10 GB 云存储 · 单文件 512 MB · 3 台电脑 · 支持叠加扩容卡</p>
          </el-card>
        </el-col>
      </el-row>
    </el-card>

    <template v-else>
      <!-- Device Selector & Live Status -->
      <el-card shadow="never">
        <template #header>
          <div class="card-header">
            <div style="display: flex; align-items: center; gap: 10px; flex-wrap: wrap;">
              <el-select v-if="dash.devices.length > 1" v-model="selectedDeviceId" style="width: 180px;" @change="loadDashboard(true)">
                <el-option v-for="d in dash.devices" :key="d.id" :label="d.name" :value="d.id" />
              </el-select>
              <span v-else class="card-title">
                <el-icon><Monitor /></el-icon>{{ dash.device_name || '尚未绑定孩子电脑' }}
              </span>
              <el-tag v-if="dash.transferring" type="primary" effect="dark">在线 · 正在同步视频素材</el-tag>
              <el-tag v-else-if="dash.online" type="success" effect="dark">在线</el-tag>
              <el-tag v-else-if="dash.latest" type="info">离线</el-tag>
              <el-tag v-else type="warning">未连接</el-tag>
              <el-text type="info" size="small">{{ dash.latest ? '上次同步 ' + dash.latest : '安装孩子端后输入 8 位配对码即可连接' }}</el-text>
            </div>
            <div style="display: flex; gap: 8px; flex-wrap: wrap;">
              <el-button size="small" @click="loadDashboard(true)">
                <el-icon><Refresh /></el-icon>刷新状态
              </el-button>
              <el-button size="small" type="primary" @click="openPairDialog">
                <el-icon><Link /></el-icon>{{ dash.device_id ? '配对 / 管理设备' : '连接孩子电脑' }}
              </el-button>
            </div>
          </div>
        </template>

        <el-row :gutter="12" style="margin-bottom: 16px;">
          <el-col :xs="12" :sm="6">
            <el-statistic title="今日游戏用时" :value="fmtDuration(dash.status?.Today)" />
          </el-col>
          <el-col :xs="12" :sm="6">
            <el-statistic title="本轮已用" :value="fmtDuration(dash.status?.Round)" />
          </el-col>
          <el-col :xs="12" :sm="6">
            <el-statistic title="当前任务" :value="dash.online ? (lessonMap[dash.status?.Lesson] || '暂无任务') : '—'" />
          </el-col>
          <el-col :xs="12" :sm="6">
            <el-statistic title="监测游戏程序" :value="dash.status?.Game || '等待连接'" />
          </el-col>
        </el-row>

        <el-alert v-if="dash.transferring" type="info" show-icon :closable="false" style="margin-bottom: 14px;"
          title="孩子电脑正在后台把新上传的视频拉取到本地磁盘缓存（拉完后以后看本地不费流量），同步期间远程指令会在当前视频下完后自动执行。" />

        <div v-if="dash.device_id" style="display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; padding-top: 12px; border-top: 1px solid #f0f2f5;">
          <div style="display: flex; gap: 10px; flex-wrap: wrap;">
            <el-button type="success" :loading="sendingCmd === 'start'" @click="sendCommand('start')">
              <el-icon><VideoPlay /></el-icon>立即开始学习
            </el-button>
            <el-button type="warning" plain :loading="sendingCmd === 'release'" @click="sendCommand('release')">
              <el-icon><Unlock /></el-icon>解除当前学习
            </el-button>
          </div>
          <el-text type="info" size="small">{{ dash.receipt }}</el-text>
        </div>
      </el-card>

      <!-- Study Plan Settings -->
      <el-card shadow="never">
        <template #header>
          <div class="card-header">
            <span class="card-title"><el-icon><EditPen /></el-icon>学习计划设置</span>
            <div style="display: flex; align-items: center; gap: 8px;">
              <el-tag :type="planDirty ? 'warning' : (dash.sync === '已同步' ? 'success' : 'info')">
                {{ planDirty ? '待发布' : dash.sync }}
              </el-tag>
              <el-button type="primary" size="small" plain @click="$router.push('/materials')">去上传 / 管理素材</el-button>
            </div>
          </div>
        </template>

        <el-empty v-if="!dash.device_id" description="请先点击上方「连接孩子电脑」完成配对，再发布学习计划" />

        <el-form v-else :model="planForm" label-width="120px" label-position="top">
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
              暂未上传 MP4 视频，请先前往「学习素材库」上传。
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
    </template>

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
const selectedDeviceId = ref(null)
const planDirty = ref(false)

const pairDialog = ref(false)
const pairDeviceName = ref('孩子的电脑')
const issuingCode = ref(false)
const pairCode = ref('')
const pairHint = ref('点击上方按钮生成 8 位数字配对码，在孩子电脑的「设备配对」输入即可（10 分钟有效）。')
let pairCountdownTimer = null
let pollTimer = null

const lessonMap = { Typing: '答题练习', Video: '看视频', Choice: 'AI 阅读答题', None: '暂无任务' }

const dash = reactive({
  loaded: false,
  devices: [],
  device_id: null,
  device_name: '',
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
const needsVideo = computed(() => planForm.mode === 'Video' || (planForm.mode === 'Alternating' && planForm.tasks.includes('Video')))
const formattedPairCode = computed(() => (pairCode.value ? `${pairCode.value.slice(0, 4)} ${pairCode.value.slice(4)}` : '•••• ••••'))

function fmtDuration(sec) {
  if (sec == null) return '—'
  return `${Math.floor(sec / 60)} 分 ${sec % 60} 秒`
}

function hydratePlanFromPolicy(policy, assets) {
  const videos = assets.filter((a) => a.kind === 'video')
  videoOrderList.value = videos
  if (planDirty.value) return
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
    hydratePlanFromPolicy(dash.policy, dash.assets)
    if (manual) ElMessage.success('已刷新最新设备状态')
  } catch (err) {
    if (manual) ElMessage.error(err.message)
  } finally {
    loading.value = false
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
    ? '孩子端收到指令后会立即进入全屏学习，确认发送吗？'
    : '确认解除当前学习并重新开始本轮游戏计时吗？'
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

onMounted(async () => {
  await refreshMe()
  await loadDashboard(false)
  pollTimer = setInterval(() => {
    if (!document.hidden && ent.value.active) loadDashboard(false)
  }, 5000)
})

onBeforeUnmount(() => {
  clearInterval(pollTimer)
  clearInterval(pairCountdownTimer)
})
</script>
