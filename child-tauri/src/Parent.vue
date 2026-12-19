<script setup>
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import {
  Lock,
  Timer,
  Reading,
  Film,
  FolderOpened,
  Refresh,
  Monitor,
  ArrowUp,
  ArrowDown,
  Delete,
  Link,
  Check,
  ArrowRight,
  Clock,
  VideoPlay,
  Switch,
  Collection,
  Key,
  Plus,
  Cloudy,
  Document,
  CircleCheck,
  Download,
} from '@element-plus/icons-vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

const tabs = [
  ['设备配对与安全', Lock],
  ['游戏计时', Timer],
  ['学习内容', Reading],
  ['视频章节', Film],
  ['素材同步', FolderOpened],
]
const descriptions = [
  '连接家长后台，管理这台电脑的访问权限。',
  '只记录目标游戏位于前台的时间。',
  '安排游戏结束后的学习任务。',
  '按列表顺序播放，每轮完成一个章节。',
  '从家长后台的共享素材中选用题库和视频。',
]
const modes = [
  ['Typing', Reading, '答题练习'],
  ['Video', VideoPlay, '观看视频'],
  ['Alternating', Switch, '交替学习'],
]
const tab = ref(0),
  state = ref(null),
  pin = ref(''),
  digits = ref(''),
  busy = ref(false)
const windows = ref([]),
  picking = ref(false),
  pickingMode = ref('main'),
  resetDialog = ref(false),
  search = ref(''),
  library = ref([]),
  update = ref(null),
  availableUpdate = ref(null)
const f = computed(() => state.value.form),
  status = computed(() => state.value.status)
const candidates = computed(() =>
  windows.value.filter((row) => row.join(' ').toLowerCase().includes(search.value.toLowerCase())),
)
// 与云端使用相同的科目编码，视频仅可作为交替项目。
const taskItems = computed(() => [...state.value.subjects, ['Video', '视频']])
const settings = (action, data = null) => invoke('settings', { action, data })
const listeners = []
const minutes = (n) => Math.floor(n / 60) + ' 分 ' + (n % 60) + ' 秒'
const mb = (n) => (n / 1048576).toFixed(2) + ' MB'
// 已设置 PIN 时两栏同时留空表示保留原 PIN。
const rules = {
  pin: [
    {
      validator: (_, v, done) =>
        done((v || !state.value.hasPin) && !/^\d{6,12}$/.test(v) ? new Error('请输入 6–12 位数字') : undefined),
    },
  ],
  confirm: [{ validator: (_, v, done) => done(v !== f.value.pin ? new Error('两次输入不一致') : undefined) }],
  minutes: [{ type: 'number', required: true, min: 1, max: 240, message: '请输入 1–240 分钟' }],
  count: [{ type: 'number', required: true, min: 6, max: 96, message: '请输入 6–96 字或题' }],
}
const formEl = ref()

async function chooseStorage(useDefault) {
  const dir = useDefault ? await settings('defaultStorage') : await invoke('pick', { kind: 'storage' })
  // 取消系统目录对话框时保留未提交的设置。
  if (dir) state.value.storage = dir
}

async function run(fn) {
  if (busy.value) return
  busy.value = true
  try {
    await fn()
  } catch (error) {
    if (!['cancel', 'close'].includes(error)) ElMessage.error(String(error))
  } finally {
    busy.value = false
  }
}

function clear() {
  state.value = null
  pin.value = digits.value = search.value = ''
  tab.value = 0
  update.value = null
  availableUpdate.value = null
  picking.value = false
  resetDialog.value = false
  windows.value = library.value = []
  ElMessageBox.close()
}
async function checkSilent() {
  try {
    const result = await invoke('check_update')
    if (state.value?.form && result) availableUpdate.value = result
  } catch {
    // 离线或网络波动时静默忽略，不打扰家长操作
  }
}
/** 设置和托盘退出共用验证窗口，授权范围以 Rust 返回的状态为准。 */
async function auth(action) {
  try {
    const data = await invoke('auth', { action, pin: pin.value })
    clear()
    state.value = data
    if (data?.form) checkSilent()
  } finally {
    pin.value = ''
  }
}
async function loadLibrary() {
  library.value = await settings('library')
}
async function navigate(i) {
  tab.value = i
  document.querySelector('.scroll')?.scrollTo(0, 0)
  if (i === 4) await loadLibrary()
}
async function pair(remove) {
  if (remove)
    await ElMessageBox.confirm('断开后将停止同步和远程控制，保留本机学习记录。', '取消配对', { type: 'warning' })
  const code = digits.value.normalize('NFKC').replace(/[\s-]/g, '')
  if (!remove && !/^\d{8}$/.test(code)) throw Error('请输入 8 位数字配对码')
  const result = await invoke('connection', { digits: remove ? '' : code })
  if (!state.value?.form) return
  state.value.status = result
  digits.value = ''
  ElMessage.success(remove ? '配对已取消' : '配对已保存')
}
/** 只提交可编辑字段，题库与视频来源在 Rust 草稿中核对；支持保存后留在设置页或保存并收起。 */
async function save(closeAfter = true) {
  try {
    await formEl.value.validate()
  } catch (errors) {
    tab.value = errors.minutes ? 1 : errors.count ? 2 : 0
    return
  }
  const fresh = await settings('save', {
    ...f.value,
    videos: state.value.rows.map((v) => v.file),
    close: closeAfter,
  })
  if (closeAfter) {
    clear()
  } else {
    if (fresh?.form) state.value = fresh
    ElMessage.success('设置已保存，可继续配置其他项')
  }
}
async function reset() {
  await settings('reset')
  state.value.bank = 0
}
/** 根据解析后的列类型匹配科目，保持当前数学或英语科目。 */
async function importItem(kind, id) {
  const data = kind === 'shared' ? await settings('use', id) : await invoke('pick', { kind })
  // 系统选择器允许取消，期间远程学习指令也可能关闭设置。
  if (!data || !state.value?.form) return
  if (kind === 'game') {
    f.value.game = data
    return
  }
  if (kind === 'extraGame') {
    addExtraGame(data)
    return
  }
  if (data.rows) {
    for (const row of data.rows) if (!state.value.rows.some((v) => v.file === row.file)) state.value.rows.push(row)
    tab.value = 3
  } else {
    state.value.bank = data.bank
    if (data.pinyin) f.value.subject = 'Pinyin'
    else if (['Pinyin', 'WorkBuddy'].includes(f.value.subject)) f.value.subject = 'General'
    tab.value = 2
  }
}
function addExtraGame(path) {
  const clean = (path || '').trim()
  if (!clean) return
  if (!f.value.extraGames) f.value.extraGames = []
  const lower = clean.toLowerCase()
  if (f.value.game?.toLowerCase() === lower || f.value.extraGames.some((x) => x.toLowerCase() === lower)) {
    ElMessage.info('该游戏程序已在监测列表中')
    return
  }
  if (f.value.extraGames.length >= 20) {
    ElMessage.warning('最多添加 20 个额外游戏程序')
    return
  }
  f.value.extraGames.push(clean)
}
function removeExtraGame(idx) {
  f.value.extraGames.splice(idx, 1)
}
async function chooseWindow(mode = 'main') {
  pickingMode.value = mode
  search.value = ''
  windows.value = await settings('windows')
  picking.value = true
}
function selectWindow(row) {
  if (pickingMode.value === 'extra') {
    addExtraGame(row[1])
  } else {
    f.value.game = row[1]
    f.value.title = ''
  }
  picking.value = false
}
async function resetTimer(scope) {
  const res = await settings('resetTimer', scope)
  if (state.value?.form && res) state.value.status = res
  resetDialog.value = false
  ElMessage.success(scope === 'today' ? '已重置今日与本轮游戏计时' : '已重置本轮游戏计时')
}
function move(i, offset) {
  const rows = state.value.rows
  rows.splice(i + offset, 0, ...rows.splice(i, 1))
}
async function erase(i) {
  await ElMessageBox.confirm('仅从章节列表移除，原始文件和学习记录将保留。', i === null ? '清空章节' : '移除章节')
  if (i === null) state.value.rows = []
  else state.value.rows.splice(i, 1)
}
/** 校验码只用于显示，安装时 Rust 使用已经过指纹校验的清单。 */
async function check(install) {
  const result = await invoke('release', { install })
  if (state.value?.form) {
    update.value = result
    availableUpdate.value = result
  }
}
onMounted(async () => {
  listeners.push(
    await listen('panel-close', clear),
    await listen('panel-open', () => {
      clear()
      run(() => auth('open'))
    }),
    await listen('status', ({ payload }) => {
      if (state.value?.form) state.value.status = payload
    }),
    await listen('library', () => {
      if (tab.value === 4) run(loadLibrary)
    }),
  )
  run(() => auth('open'))
})
onUnmounted(() => listeners.forEach((stop) => stop()))
</script>

<template>
  <div v-if="state?.locked" class="gate">
    <section class="gate-panel">
      <div class="brand"><img src="./book.svg" alt="" />学习端</div>
      <h2>{{ state.quit ? '退出学习端' : '家长验证' }}</h2>
      <p>{{ state.quit ? '输入家长 PIN 后，计时和学习提醒将停止。' : '请输入家长 PIN，打开这台电脑的设置。' }}</p>
      <el-input
        :prefix-icon="Lock"
        autofocus
        v-model="pin"
        type="password"
        maxlength="12"
        size="large"
        placeholder="6–12 位数字"
        @keyup.enter="run(() => auth('verify'))"
      />
      <div class="actions">
        <el-button text @click="run(() => auth('close'))">取消</el-button
        ><el-button type="primary" size="large" :loading="busy" @click="run(() => auth('verify'))"
          >验证并{{ state.quit ? '退出' : '打开' }}</el-button
        >
      </div>
    </section>
  </div>
  <div v-else-if="state?.form" class="shell">
    <aside>
      <div class="brand">
        <img src="./book.svg" alt="" /><strong>学习端</strong>
      </div>
      <nav aria-label="家长设置">
        <div class="nav-label">家长设置</div>
        <button
          v-for="([name, icon], i) in tabs"
          :key="name"
          :class="{ selected: tab === i }"
          :aria-current="tab === i ? 'page' : undefined"
          @click="run(() => navigate(i))"
        >
          <el-icon><component :is="icon" /></el-icon>{{ name }}
          <el-icon v-if="tab === i" class="nav-arrow"><ArrowRight /></el-icon>
        </button>
      </nav>
      <div class="stats">
        <div class="row"><el-icon><Clock /></el-icon>{{ status.playing ? '正在计时' : '今日游戏时长' }}</div>
        <strong>{{ minutes(status.today) }}</strong>
        <div class="row" style="justify-content: space-between; gap: 6px;">
          <span>本轮 {{ minutes(status.round) }}</span>
          <el-button link type="primary" size="small" :disabled="busy" @click="resetDialog = true">重置</el-button>
        </div>
      </div>
    </aside>
    <main>
      <header>
        <div>
          <h2>{{ tabs[tab][0] }}</h2>
          <p>{{ descriptions[tab] }}</p>
        </div>
        <span class="sync" :class="{ online: status.sync === '在线', failed: status.sync === '同步失败' }">
          <i></i>{{ status.paired ? '云端 · ' + status.sync : '设备未配对' }}
        </span>
      </header>
      <div class="scroll">
        <el-alert v-if="status.saveError" type="error" title="无法保存进度，请检查磁盘空间" :closable="false" />
        <el-form ref="formEl" :model="f" :rules="rules" label-position="top" @submit.prevent>
          <div v-show="tab === 0" class="page">
            <section class="box pairing">
              <h3>
                <el-icon><CircleCheck v-if="status.paired" /><Link v-else /></el-icon>
                {{ status.paired ? '已连接家长后台' : '连接家长后台' }}
              </h3>
              <p>{{ status.paired ? '已开启计划同步，支持接收家长指令。' : '在家长后台生成一次性配对码，输入后立即配对。' }}</p>
              <div class="row" v-if="!status.paired">
                <el-input
                  v-model="digits"
                  class="digits"
                  maxlength="12"
                  clearable
                  placeholder="输入 8 位配对码"
                  size="large"
                  @keyup.enter="run(() => pair(false))"
                />
                <el-button type="primary" size="large" :loading="busy" @click="run(() => pair(false))"
                  >立即配对</el-button
                >
              </div>
              <el-button v-else type="danger" plain :disabled="busy" @click="run(() => pair(true))"
                >取消配对</el-button
              >
            </section>
            <section class="box">
              <h3><el-icon><Key /></el-icon>{{ state.hasPin ? '修改' : '设置' }}家长 PIN</h3>
              <p>
                打开设置、退出学习端或紧急解锁时需要验证。{{
                  state.hasPin ? '留空将保留现有 PIN。' : ''
                }}
              </p>
              <div class="grid">
                <el-form-item label="新 PIN" prop="pin"
                  ><el-input
                    v-model="f.pin"
                    type="password"
                    maxlength="12"
                    show-password
                    placeholder="6–12 位数字"
                /></el-form-item>
                <el-form-item label="确认 PIN" prop="confirm"
                  ><el-input v-model="f.confirm" type="password" maxlength="12" placeholder="再次输入新 PIN"
                /></el-form-item>
              </div>
            </section>
          </div>
          <div v-show="tab === 1" class="page">
            <section class="box">
              <h3><el-icon><Monitor /></el-icon>目标游戏</h3>
              <p>已自动追踪所选游戏大厅启动的子游戏进程与同目录游戏（如 QQ 游戏大厅跳转子游戏）；若子游戏安装在独立目录或需同时监测多个游戏，可在下方添加。</p>
              <el-form-item label="主游戏程序或快捷方式"
                ><div class="row full">
                  <el-input v-model="f.game" clearable placeholder="选择 .exe 或 .lnk 文件" /><el-button
                    @click="run(() => importItem('game'))"
                    >浏览</el-button
                  ><el-button :icon="Monitor" @click="run(() => chooseWindow('main'))">从窗口选择</el-button>
                </div></el-form-item
              >
              <el-form-item label="更多游戏或子游戏（可选）">
                <div style="width: 100%; display: flex; flex-direction: column; gap: 8px;">
                  <div class="row">
                    <el-button size="small" :icon="Plus" @click="run(() => importItem('extraGame'))">浏览添加</el-button>
                    <el-button size="small" :icon="Monitor" @click="run(() => chooseWindow('extra'))">从窗口添加</el-button>
                  </div>
                  <div v-if="f.extraGames?.length" style="display: flex; flex-direction: column; gap: 6px;">
                    <div
                      v-for="(item, idx) in f.extraGames"
                      :key="item"
                      class="row"
                      style="justify-content: space-between; background: #f3f8f7; padding: 6px 10px; border-radius: 8px; font-size: 13px;"
                    >
                      <span style="overflow: hidden; text-overflow: ellipsis; white-space: nowrap;" :title="item">{{ item }}</span>
                      <el-button link type="danger" :icon="Delete" @click="removeExtraGame(idx)">移除</el-button>
                    </div>
                  </div>
                </div>
              </el-form-item>
              <el-form-item label="窗口标题关键词"
                ><el-input v-model="f.title" clearable placeholder="留空时匹配该程序及其子游戏的所有前台窗口"
              /></el-form-item>
            </section>
            <section class="box">
              <h3><el-icon><Timer /></el-icon>计时规则</h3>
              <div class="grid">
                <el-form-item label="每轮游戏时长（分钟）" prop="minutes"
                  ><el-input-number v-model="f.minutes" :min="1" :max="240" :precision="0"
                /></el-form-item>
                <el-form-item label="启用计时"
                  ><el-switch v-model="f.enabled" :disabled="!f.game && !f.extraGames?.length" /><span class="tip">{{
                    f.game || f.extraGames?.length ? '仅累计前台时长' : '请先指定游戏'
                  }}</span></el-form-item
                >
              </div>
              <div class="row" style="justify-content: space-between; flex-wrap: wrap;">
                <el-checkbox v-model="f.autorun">登录 Windows 后自动运行</el-checkbox>
                <el-button plain type="warning" :disabled="busy" @click="resetDialog = true">重置游戏计时</el-button>
              </div>
            </section>
          </div>
          <div v-show="tab === 2" class="page">
            <section class="box">
              <h3><el-icon><Reading /></el-icon>学习安排</h3>
              <div class="modes" role="group" aria-label="学习模式">
                <button
                  v-for="[id, icon, label] in modes"
                  :key="id"
                  type="button"
                  :aria-pressed="f.mode === id"
                  @click="f.mode = id"
                >
                  <el-icon><component :is="icon" /></el-icon>{{ label }}
                  <el-icon v-if="f.mode === id"><CircleCheck /></el-icon>
                </button>
              </div>
              <el-form-item v-if="f.mode === 'Alternating'" label="交替项目 · 至少两项，按勾选顺序轮换"
                ><el-checkbox-group v-model="f.tasks"
                  ><el-checkbox v-for="[id, name] in taskItems" :key="id" :value="id">{{
                    name
                  }}</el-checkbox></el-checkbox-group
                ></el-form-item
              >
              <el-form-item v-if="f.mode !== 'Video'" label="答题科目"
                ><el-radio-group v-model="f.subject" @change="run(reset)"
                  ><el-radio v-for="[id, name] in state.subjects" :key="id" :value="id">{{
                    name
                  }}</el-radio></el-radio-group
                ></el-form-item
              >
              <el-form-item v-show="f.mode !== 'Video'" prop="count" label="每轮字数或题量"
                ><el-input-number v-model="f.count" :min="6" :max="96" :precision="0" /><span class="tip"
                  >AI 启蒙每课从 6 题开始</span
                ></el-form-item
              >
            </section>
            <section class="box" v-if="f.mode !== 'Video'">
              <h3>
                <el-icon><Collection /></el-icon>
                {{
                  f.subject === 'WorkBuddy'
                    ? 'WorkBuddy AI 启蒙'
                    : state.bank
                      ? '自定义题库 · ' + state.bank + ' 条'
                      : '内置题库'
                }}
              </h3>
              <p v-if="f.subject === 'WorkBuddy'">
                共 15 课，150 道选择题。先阅读再答题，答错重考，每错 3 次加 1 题。
              </p>
              <template v-else
                ><p>
                  CSV / TSV，首行为「{{
                    f.subject === 'Pinyin' ? '汉字、拼音' : '题目、答案'
                  }}」两列。切换科目将重置自定义题库。配对后导入内容会同步到素材库。
                </p>
                <el-button @click="run(() => importItem('bank'))">导入题库</el-button
                ><el-button :disabled="!state.bank" @click="run(reset)">恢复内置题库</el-button></template
              >
            </section>
          </div>
          <section class="box" v-if="tab === 3">
            <div class="row">
              <h3><el-icon><Film /></el-icon>章节顺序 <small>{{ state.rows.length }}</small></h3>
              <div class="grow" />
              <el-button type="primary" :icon="Plus" @click="run(() => importItem('video'))">添加 MP4</el-button
              ><el-button :icon="FolderOpened" @click="run(() => importItem('folder'))">导入文件夹</el-button
              ><el-button :disabled="!state.rows.length" @click="run(() => erase(null))">清空</el-button>
            </div>
            <p>每个文件最多 512 MB。配对后，导入的视频会同步到素材库。</p>
            <el-form-item label="看视频人脸防抖宽容度" style="margin-bottom: 10px;">
              <el-radio-group v-model="f.faceGrace">
                <el-radio :value="2">标准（2 秒，推荐）</el-radio>
                <el-radio :value="4">宽松（4 秒，适合暗光或爱动的小朋友）</el-radio>
              </el-radio-group>
            </el-form-item>
            <el-table :data="state.rows" stripe>
              <template #empty>
                <div class="empty">
                  <el-icon><Film /></el-icon><b>还没有视频章节</b>
                  <span>添加 MP4 或导入整个文件夹，保留原有目录名称。</span>
                </div>
              </template>
              <el-table-column type="index" width="48" />
              <el-table-column prop="name" label="章节" min-width="150" show-overflow-tooltip />
              <el-table-column label="进度" width="152"
                ><template #default="{ row }"
                  ><el-progress v-if="row.percent !== null" :percentage="row.percent" /><span v-else>{{
                    minutes(row.seconds)
                  }}</span></template
                ></el-table-column
              >
              <el-table-column label="调整顺序" width="143" fixed="right"
                ><template #default="{ $index: i }">
                  <el-button link :icon="ArrowUp" title="上移" :disabled="!i" @click="move(i, -1)" />
                  <el-button
                    link
                    :icon="ArrowDown"
                    title="下移"
                    :disabled="i === state.rows.length - 1"
                    @click="move(i, 1)"
                  />
                  <el-button
                    link
                    type="danger"
                    :icon="Delete"
                    title="移除"
                    @click="run(() => erase(i))"
                  /> </template
              ></el-table-column>
            </el-table>
          </section>
          <section class="box" v-if="tab === 4">
            <div class="row">
              <h3>素材存放位置</h3>
              <div class="grow" />
              <el-button link @click="run(() => chooseStorage(true))">恢复默认</el-button>
              <el-button type="primary" plain :disabled="busy" @click="run(() => chooseStorage(false))">选择文件夹</el-button>
            </div>
            <el-input readonly :model-value="state.storage" :title="state.storage" />
            <p>保存后，新下载的素材和待上传题库写入此处。原有文件和学习记录保留在原位置。</p>
          </section>
          <section class="box" v-if="tab === 4">
            <div class="row">
              <h3><el-icon><Cloudy /></el-icon>共享素材库</h3>
              <div class="grow" />
              <el-button :icon="Refresh" @click="run(loadLibrary)">刷新列表</el-button>
            </div>
            <p>
              {{
                status.paired
                  ? '待上传 ' + status.pending + ' 项。已缓存的内容可直接选用。'
                  : '配对后可同步云端题库和视频。'
              }}
            </p>
            <el-alert v-if="status.transfer" type="warning" :title="status.transfer" :closable="false" />
            <el-table :data="library" stripe>
              <template #empty>
                <div class="empty">
                  <el-icon><Document /></el-icon><b>{{ status.paired ? '暂无共享素材' : '设备尚未配对' }}</b>
                  <span v-if="status.paired">可在家长后台或学习端导入题库和视频。</span>
                  <el-button v-else link type="primary" @click="run(() => navigate(0))">前往设备配对</el-button>
                </div>
              </template>
              <el-table-column prop="name" label="名称" min-width="135" show-overflow-tooltip />
              <el-table-column label="类型" width="72"
                ><template #default="{ row }">{{
                  row.kind === 'video' ? '视频' : '题库'
                }}</template></el-table-column
              >
              <el-table-column label="大小" width="108"
                ><template #default="{ row }">{{ mb(row.size) }}</template></el-table-column
              >
              <el-table-column label="本机缓存" width="105"
                ><template #default="{ row }"
                  ><el-tag :type="row.cached ? 'success' : 'info'">{{
                    row.cached ? '已缓存' : '待下载'
                  }}</el-tag></template
                ></el-table-column
              >
              <el-table-column label="操作" width="74" fixed="right"
                ><template #default="{ row }"
                  ><el-button
                    link
                    type="primary"
                    :disabled="!row.cached"
                    @click="run(() => importItem('shared', row.id))"
                    >选用</el-button
                  ></template
                ></el-table-column
              >
            </el-table>
          </section>
        </el-form>
      </div>
      <footer>
        <el-button link type="primary" :icon="Refresh" :disabled="busy" @click="run(() => check(false))"
          >检查更新</el-button
        >
        <span class="tip">v{{ state.version }}</span>
        <el-button
          v-if="availableUpdate?.newer"
          type="success"
          size="small"
          :icon="Download"
          :loading="busy"
          @click="run(() => check(true))"
        >
          立即更新 v{{ availableUpdate.version }}
        </el-button>
        <div class="grow" />
        <el-button :disabled="busy" @click="run(() => auth('close'))">收起</el-button>
        <el-button type="primary" plain :loading="busy" @click="run(() => save(false))">保存设置</el-button>
        <el-button type="primary" :icon="Check" :loading="busy" @click="run(() => save(true))">保存并收起</el-button>
      </footer>
    </main>
    <el-dialog v-model="picking" title="选择正在运行的游戏" width="75%" destroy-on-close>
      <el-input v-model="search" placeholder="搜索窗口标题或程序路径" clearable />
      <el-table :data="candidates" max-height="330" empty-text="未找到可选窗口" @row-dblclick="selectWindow">
        <el-table-column label="窗口标题" prop="0" show-overflow-tooltip /><el-table-column
          label="程序路径"
          prop="1"
          show-overflow-tooltip
        />
        <el-table-column width="76"
          ><template #default="{ row }"
            ><el-button link type="primary" @click="selectWindow(row)">选择</el-button></template
          ></el-table-column
        >
      </el-table>
    </el-dialog>
    <el-dialog v-model="resetDialog" title="重置游戏计时" width="440px">
      <p>当前统计：今日已用 <b>{{ minutes(status.today) }}</b>，本轮已用 <b>{{ minutes(status.round) }}</b>。</p>
      <p style="margin-bottom: 12px;">请选择需要重置的范围（立即生效并同步到家长后台）：</p>
      <div style="display: flex; flex-direction: column; gap: 10px;">
        <el-button type="primary" plain :loading="busy" @click="run(() => resetTimer('round'))" style="margin: 0;">
          仅重置本轮计时（保留今日累计）
        </el-button>
        <el-button type="danger" plain :loading="busy" @click="run(() => resetTimer('today'))" style="margin: 0;">
          重置今日与本轮计时（全部清零）
        </el-button>
      </div>
      <template #footer>
        <el-button @click="resetDialog = false">取消</el-button>
      </template>
    </el-dialog>
    <el-dialog
      :model-value="!!update"
      @close="update = null"
      :title="update?.newer ? '发现新版本' : '当前已是最新版本'"
      width="540px"
    >
      <template v-if="update"
        ><b>v{{ update.version }} · {{ mb(update.size) }}</b>
        <p>{{ update.notes }}</p>
        <p>SHA-256</p>
        <code>{{ update.sha }}</code>
        <p v-if="update.newer">校验成功后将关闭并更新应用，请先保存未提交的设置。</p></template
      >
      <template #footer
        ><el-button @click="update = null">关闭</el-button
        ><el-button v-if="update?.newer" type="primary" :loading="busy" @click="run(() => check(true))"
          >下载并安装</el-button
        ></template
      >
    </el-dialog>
  </div>
</template>
