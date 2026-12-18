<template>
  <div class="page-section">
    <el-card shadow="never">
      <el-tabs v-model="activeTab" @tab-change="onTabChange">
        <el-tab-pane label="数据概览与批量制卡" name="overview" />
        <el-tab-pane label="卡密管理" name="keys" />
        <el-tab-pane label="用户与配额管理" name="users" />
        <el-tab-pane label="站点与邮箱设置" name="settings" />
      </el-tabs>

      <!-- TAB 1: Overview + Generate Keys -->
      <template v-if="activeTab === 'overview'">
        <el-row :gutter="12" style="margin-bottom: 18px;">
          <el-col :xs="12" :sm="8" :md="4"><el-statistic title="注册家长" :value="stats.users_total" /></el-col>
          <el-col :xs="12" :sm="8" :md="4"><el-statistic title="已激活家庭" :value="stats.users_active" /></el-col>
          <el-col :xs="12" :sm="8" :md="4"><el-statistic title="绑定孩子电脑" :value="stats.devices_total" /></el-col>
          <el-col :xs="12" :sm="8" :md="4"><el-statistic title="未使用卡密" :value="stats.keys_unused" /></el-col>
          <el-col :xs="12" :sm="8" :md="4"><el-statistic title="物理总存储" :value="stats.physical_text" /></el-col>
          <el-col :xs="12" :sm="8" :md="4"><el-statistic title="去重节省空间" :value="stats.saved_text" /></el-col>
        </el-row>

        <el-alert type="success" :closable="false" style="margin-bottom: 16px;"
          title="卡密规则说明：进阶版、Plus 版及空间扩容卡均自动包含基础版永久买断激活，买家直接输入一张卡密即可一步激活使用，无需先买基础卡。" />

        <el-form :model="genForm" label-position="top">
          <el-row :gutter="14">
            <el-col :xs="24" :md="11">
              <el-form-item label="卡密套餐类型">
                <el-select v-model="genForm.preset" style="width: 100%;">
                  <el-option v-for="p in keyPresets" :key="p.id" :label="p.label" :value="p.id" />
                </el-select>
              </el-form-item>
            </el-col>
            <el-col :xs="12" :md="4">
              <el-form-item label="生成数量">
                <el-input-number v-model="genForm.count" :min="1" :max="100" style="width: 100%;" />
              </el-form-item>
            </el-col>
            <el-col :xs="12" :md="6">
              <el-form-item label="批次备注">
                <el-input v-model="genForm.note" placeholder="如：闲鱼 / 淘宝 / 自用" />
              </el-form-item>
            </el-col>
            <el-col :xs="24" :md="3" style="display: flex; align-items: flex-end; padding-bottom: 18px;">
              <el-button type="primary" :loading="generating" style="width: 100%;" @click="onGenerateKeys">生成卡密</el-button>
            </el-col>
          </el-row>
        </el-form>

        <div v-if="generatedCodes.length" style="margin-top: 8px;">
          <div class="card-header" style="margin-bottom: 8px;">
            <strong>新生成的 {{ generatedCodes.length }} 张卡密</strong>
            <el-button size="small" type="success" plain @click="copyText(generatedCodes.join('\n'))">一键复制全部</el-button>
          </div>
          <el-input type="textarea" :rows="Math.min(generatedCodes.length, 8)" :model-value="generatedCodes.join('\n')" readonly />
        </div>
      </template>

      <!-- TAB 2: License Keys with Pagination -->
      <template v-if="activeTab === 'keys'">
        <div class="filter-bar">
          <el-select v-model="keyFilter.status" style="width: 130px;" @change="onKeyFilter">
            <el-option label="全部状态" value="all" />
            <el-option label="未使用" value="unused" />
            <el-option label="已兑换" value="used" />
            <el-option label="已作废" value="revoked" />
          </el-select>
          <el-select v-model="keyFilter.key_type" style="width: 210px;" @change="onKeyFilter">
            <el-option label="全部类型" value="all" />
            <el-option v-for="(label, val) in keyTypeLabels" :key="val" :label="label" :value="val" />
          </el-select>
          <el-input v-model="keyFilter.keyword" placeholder="搜索卡密 / 备注 / 兑换人" clearable style="width: 220px;" @keyup.enter="onKeyFilter" @clear="onKeyFilter" />
          <el-button type="primary" plain @click="onKeyFilter">查询</el-button>
        </div>

        <el-table :data="keysState.items" v-loading="keysLoading" border stripe style="width: 100%;">
          <el-table-column label="卡密" min-width="185">
            <template #default="{ row }">
              <span style="font-family: ui-monospace, Consolas, monospace; font-weight: 600;">{{ row.code }}</span>
              <el-button link type="primary" size="small" style="margin-left: 6px;" @click="copyText(row.code)">复制</el-button>
            </template>
          </el-table-column>
          <el-table-column prop="key_type_label" label="卡密类型" min-width="210" show-overflow-tooltip />
          <el-table-column label="空间 / 周期" width="135">
            <template #default="{ row }">
              {{ row.quota_text }} / {{ row.duration_days === 0 ? '永久' : row.duration_days + '天' }}
            </template>
          </el-table-column>
          <el-table-column label="状态" width="90" align="center">
            <template #default="{ row }">
              <el-tag :type="row.status === 'unused' ? 'success' : (row.status === 'used' ? 'info' : 'danger')" size="small">
                {{ row.status === 'unused' ? '未使用' : (row.status === 'used' ? '已兑换' : '已作废') }}
              </el-tag>
            </template>
          </el-table-column>
          <el-table-column prop="used_by_username" label="兑换账号" width="130">
            <template #default="{ row }">{{ row.used_by_username || '—' }}</template>
          </el-table-column>
          <el-table-column prop="note" label="备注" min-width="110" show-overflow-tooltip>
            <template #default="{ row }">{{ row.note || '—' }}</template>
          </el-table-column>
          <el-table-column label="操作" width="90" align="center" fixed="right">
            <template #default="{ row }">
              <el-button v-if="row.status === 'unused'" type="danger" link size="small" @click="onRevokeKey(row)">作废</el-button>
              <span v-else style="color: #c0c4cc;">—</span>
            </template>
          </el-table-column>
        </el-table>

        <div class="pagination-bar">
          <el-pagination
            v-model:current-page="keyPage.page"
            v-model:page-size="keyPage.pageSize"
            :page-sizes="[10, 20, 50]"
            :total="keysState.total"
            layout="total, sizes, prev, pager, next"
            background
            @size-change="loadKeys"
            @current-change="loadKeys"
          />
        </div>
      </template>

      <!-- TAB 3: Users & Quotas with Pagination -->
      <template v-if="activeTab === 'users'">
        <div class="filter-bar">
          <el-input v-model="userFilter.keyword" placeholder="搜索家长账号..." clearable style="width: 240px;" @keyup.enter="onUserFilter" @clear="onUserFilter" />
          <el-button type="primary" plain @click="onUserFilter">查询</el-button>
        </div>

        <el-table :data="usersState.items" v-loading="usersLoading" border stripe style="width: 100%;">
          <el-table-column prop="id" label="ID" width="70" />
          <el-table-column label="账号" min-width="150">
            <template #default="{ row }">
              <span>{{ row.username }}</span>
              <el-tag v-if="row.role === 'admin'" type="danger" size="small" style="margin-left: 6px;">管理员</el-tag>
            </template>
          </el-table-column>
          <el-table-column label="当前套餐" min-width="160">
            <template #default="{ row }">
              <el-tag :type="row.entitlement.active ? 'success' : 'warning'" size="small">{{ row.entitlement.tier_label }}</el-tag>
              <div v-if="row.entitlement.plan_expires_at" style="font-size: 12px; color: #909399;">至 {{ row.entitlement.plan_expires_at }}</div>
            </template>
          </el-table-column>
          <el-table-column label="存储已用 / 配额" width="165">
            <template #default="{ row }">{{ row.used_text }} / {{ row.entitlement.quota_text }}</template>
          </el-table-column>
          <el-table-column label="设备数" width="90" align="center">
            <template #default="{ row }">{{ row.device_count }} / {{ row.entitlement.max_devices }}</template>
          </el-table-column>
          <el-table-column label="状态" width="85" align="center">
            <template #default="{ row }">
              <el-tag :type="row.disabled ? 'danger' : 'success'" size="small">{{ row.disabled ? '已停用' : '正常' }}</el-tag>
            </template>
          </el-table-column>
          <el-table-column label="操作" width="165" align="center" fixed="right">
            <template #default="{ row }">
              <el-button type="primary" link size="small" @click="openEditUser(row)">编辑权限</el-button>
              <el-button type="warning" link size="small" @click="onResetUserPassword(row)">重置密码</el-button>
            </template>
          </el-table-column>
        </el-table>

        <div class="pagination-bar">
          <el-pagination
            v-model:current-page="userPage.page"
            v-model:page-size="userPage.pageSize"
            :page-sizes="[10, 20, 50]"
            :total="usersState.total"
            layout="total, sizes, prev, pager, next"
            background
            @size-change="loadUsers"
            @current-change="loadUsers"
          />
        </div>
      </template>

      <!-- TAB 4: Commercial Storefront & Announcement Settings -->
      <template v-if="activeTab === 'settings'">
        <MailSettings />
        <h3>商业配置与公告</h3>
        <el-form :model="storeForm" label-position="top" v-loading="settingsLoading" style="max-width: 760px;">
          <el-form-item label="顶部全局公告（留空则不显示，所有家长登录后可见）">
            <el-input v-model="storeForm.announcement" placeholder="例如：新版学习端 已发布，支持一键检查更新！" clearable />
          </el-form-item>
          <el-form-item label="官方购卡链接（闲鱼 / 淘宝 / 发卡网 URL，留空则仅展示客服联系文案）">
            <el-input v-model="storeForm.buy_url" placeholder="https://..." clearable />
          </el-form-item>
          <el-form-item label="客服微信 / 购买联系方式">
            <el-input v-model="storeForm.contact_text" placeholder="例如：加客服微信 xxxxx 购卡秒发" />
          </el-form-item>
          <el-form-item label="购买与兑换引导步骤">
            <el-input v-model="storeForm.buy_guide" type="textarea" :rows="3" />
          </el-form-item>
          <el-row :gutter="12">
            <el-col :xs="24" :sm="8">
              <el-form-item label="基础版展示价"><el-input v-model="storeForm.price_basic" /></el-form-item>
            </el-col>
            <el-col :xs="24" :sm="8">
              <el-form-item label="进阶版展示价"><el-input v-model="storeForm.price_pro" /></el-form-item>
            </el-col>
            <el-col :xs="24" :sm="8">
              <el-form-item label="Plus 版展示价"><el-input v-model="storeForm.price_plus" /></el-form-item>
            </el-col>
            <el-col :xs="24" :sm="12">
              <el-form-item label="扩容 +2GB 展示价"><el-input v-model="storeForm.price_addon_2g" /></el-form-item>
            </el-col>
            <el-col :xs="24" :sm="12">
              <el-form-item label="扩容 +5GB 展示价"><el-input v-model="storeForm.price_addon_5g" /></el-form-item>
            </el-col>
          </el-row>
          <el-button type="primary" :loading="savingSettings" @click="saveStoreSettings">保存商业配置与公告</el-button>
        </el-form>
      </template>
    </el-card>

    <!-- Edit User Dialog -->
    <el-dialog v-model="editDialog" :title="`编辑用户：${editForm.username}`" width="min(460px, 94vw)">
      <el-form :model="editForm" label-position="top">
        <el-form-item label="套餐档位（进阶/Plus 均自动包含基础买断）">
          <el-select v-model="editForm.plan_tier" style="width: 100%;">
            <el-option label="未激活" value="none" />
            <el-option label="基础版（永久买断 · 500MB）" value="basic" />
            <el-option label="进阶版（2GB · 单文件300MB · 2台）" value="pro" />
            <el-option label="Plus 版（10GB · 单文件512MB · 3台）" value="plus" />
          </el-select>
        </el-form-item>
        <el-form-item v-if="editForm.plan_tier === 'pro' || editForm.plan_tier === 'plus'" label="有效天数（0 或留空表示永久）">
          <el-input-number v-model="editForm.duration_days" :min="0" :max="3650" style="width: 100%;" />
        </el-form-item>
        <el-form-item label="自定义总配额（MB，留空则按套餐自动计算）">
          <el-input v-model="editForm.custom_quota_mb" placeholder="留空按套餐自动计算" clearable />
        </el-form-item>
        <el-form-item label="账号状态">
          <el-switch v-model="editForm.disabled" active-text="已停用" inactive-text="正常" />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="editDialog = false">取消</el-button>
        <el-button type="primary" :loading="savingUser" @click="saveUser">保存修改</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<script setup>
import MailSettings from '../components/MailSettings.vue'
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ElMessage, ElMessageBox } from 'element-plus'
import { apiRequest, authState, refreshMe } from '../api'

const route = useRoute()
const router = useRouter()
const activeTab = ref(route.meta.tab || 'overview')

const stats = reactive({
  users_total: 0,
  users_active: 0,
  devices_total: 0,
  keys_unused: 0,
  physical_text: '0 MB',
  saved_text: '0 MB',
})

const genForm = reactive({ preset: 'basic_lifetime', count: 5, note: '' })
const generating = ref(false)
const generatedCodes = ref([])

const keysLoading = ref(false)
const keyFilter = reactive({ status: 'all', key_type: 'all', keyword: '' })
const keyPage = reactive({ page: 1, pageSize: 10 })
const keysState = reactive({ items: [], total: 0 })

const usersLoading = ref(false)
const userFilter = reactive({ keyword: '' })
const userPage = reactive({ page: 1, pageSize: 10 })
const usersState = reactive({ items: [], total: 0 })

const settingsLoading = ref(false)
const savingSettings = ref(false)
const storeForm = reactive({
  announcement: '',
  buy_url: '',
  contact_text: '',
  buy_guide: '',
  price_basic: '',
  price_pro: '',
  price_plus: '',
  price_addon_2g: '',
  price_addon_5g: '',
})

const editDialog = ref(false)
const savingUser = ref(false)
const editForm = reactive({
  id: null,
  username: '',
  plan_tier: 'basic',
  duration_days: 365,
  custom_quota_mb: '',
  disabled: false,
})

const keyPresets = computed(() => authState.meta.key_presets || [])
const keyTypeLabels = computed(() => authState.meta.key_type_labels || {})

watch(
  () => route.meta.tab,
  (t) => {
    if (t) {
      activeTab.value = t
      loadCurrentTab()
    }
  }
)

function onTabChange(tab) {
  const path = tab === 'overview' ? '/admin' : `/admin/${tab}`
  if (route.path !== path) router.push(path)
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text)
    ElMessage.success('已复制到剪贴板')
  } catch {
    ElMessage.warning('浏览器限制自动复制，请手动全选复制')
  }
}

async function loadOverview() {
  try {
    const res = await apiRequest('/api/v1/admin/overview')
    Object.assign(stats, res.stats)
  } catch (err) {
    ElMessage.error(err.message)
  }
}

async function onGenerateKeys() {
  generating.value = true
  try {
    const res = await apiRequest('/api/v1/admin/keys/generate', {
      method: 'POST',
      body: { preset: genForm.preset, count: genForm.count, note: genForm.note },
    })
    generatedCodes.value = res.codes || []
    ElMessage.success(res.message)
    await loadOverview()
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    generating.value = false
  }
}

async function loadKeys() {
  keysLoading.value = true
  try {
    const qs = new URLSearchParams({
      page: String(keyPage.page),
      page_size: String(keyPage.pageSize),
      status: keyFilter.status,
      key_type: keyFilter.key_type,
      keyword: keyFilter.keyword.trim(),
    })
    const res = await apiRequest(`/api/v1/admin/keys?${qs.toString()}`)
    keysState.items = res.items || []
    keysState.total = res.total || 0
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    keysLoading.value = false
  }
}

function onKeyFilter() {
  keyPage.page = 1
  loadKeys()
}

async function onRevokeKey(row) {
  try {
    await ElMessageBox.confirm(`确定作废卡密 ${row.code}？`, '作废卡密', { type: 'warning' })
    const res = await apiRequest(`/api/v1/admin/keys/${row.id}/revoke`, { method: 'POST' })
    ElMessage.success(res.message)
    await loadKeys()
  } catch (err) {
    if (err !== 'cancel') ElMessage.error(err.message || '操作失败')
  }
}

async function loadUsers() {
  usersLoading.value = true
  try {
    const qs = new URLSearchParams({
      page: String(userPage.page),
      page_size: String(userPage.pageSize),
      keyword: userFilter.keyword.trim(),
    })
    const res = await apiRequest(`/api/v1/admin/users?${qs.toString()}`)
    usersState.items = res.items || []
    usersState.total = res.total || 0
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    usersLoading.value = false
  }
}

function onUserFilter() {
  userPage.page = 1
  loadUsers()
}

function openEditUser(row) {
  editForm.id = row.id
  editForm.username = row.username
  editForm.plan_tier = row.entitlement.tier
  editForm.duration_days = row.entitlement.plan_expires_at ? 365 : 0
  editForm.custom_quota_mb = row.custom_quota_mb != null ? String(row.custom_quota_mb) : ''
  editForm.disabled = !!row.disabled
  editDialog.value = true
}

async function saveUser() {
  savingUser.value = true
  try {
    const res = await apiRequest(`/api/v1/admin/users/${editForm.id}/update`, {
      method: 'POST',
      body: {
        plan_tier: editForm.plan_tier,
        duration_days: editForm.duration_days,
        custom_quota_mb: editForm.custom_quota_mb === '' ? '' : Number(editForm.custom_quota_mb),
        disabled: editForm.disabled,
      },
    })
    ElMessage.success(res.message)
    editDialog.value = false
    await loadUsers()
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    savingUser.value = false
  }
}

async function onResetUserPassword(row) {
  try {
    const { value } = await ElMessageBox.prompt(`为用户「${row.username}」设置新密码（至少 6 位）：`, '重置用户密码', {
      confirmButtonText: '确认重置',
      cancelButtonText: '取消',
      inputPattern: /^.{6,128}$/,
      inputErrorMessage: '密码长度需在 6–128 位之间',
    })
    const res = await apiRequest(`/api/v1/admin/users/${row.id}/reset-password`, {
      method: 'POST',
      body: { new_password: value },
    })
    ElMessage.success(res.message)
  } catch (err) {
    if (err !== 'cancel') ElMessage.error(err.message || '重置失败')
  }
}

async function loadStoreSettings() {
  settingsLoading.value = true
  try {
    const res = await apiRequest('/api/v1/admin/settings')
    Object.assign(storeForm, res.settings || {})
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    settingsLoading.value = false
  }
}

async function saveStoreSettings() {
  savingSettings.value = true
  try {
    const res = await apiRequest('/api/v1/admin/settings', {
      method: 'POST',
      body: { ...storeForm },
    })
    authState.store = { ...authState.store, ...(res.settings || {}) }
    ElMessage.success(res.message)
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    savingSettings.value = false
  }
}

async function loadCurrentTab() {
  if (activeTab.value === 'overview') await loadOverview()
  else if (activeTab.value === 'keys') await loadKeys()
  else if (activeTab.value === 'users') await loadUsers()
  else if (activeTab.value === 'settings') await loadStoreSettings()
}

onMounted(async () => {
  await refreshMe()
  await loadCurrentTab()
})
</script>
