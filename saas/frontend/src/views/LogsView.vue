<template>
  <div class="page-section">
    <el-card shadow="never">
      <template #header>
        <div class="card-header">
          <span class="card-title"><el-icon><List /></el-icon>家长操作记录</span>
          <el-button size="small" @click="loadLogs"><el-icon><Refresh /></el-icon>刷新</el-button>
        </div>
      </template>

      <div class="filter-bar">
        <el-select v-model="actionFilter" clearable style="width: 190px;" @change="onFilterChange">
          <el-option label="全部操作类型" value="all" />
          <el-option label="发布学习计划" value="publish_policy" />
          <el-option label="发送远程指令" value="send_command" />
          <el-option label="暂停/中断同步" value="sync_pause" />
          <el-option label="恢复素材同步" value="sync_resume" />
          <el-option label="上传素材" value="upload_asset" />
          <el-option label="导入 ZIP 压缩包" value="upload_zip" />
          <el-option label="删除素材" value="delete_asset" />
          <el-option label="兑换卡密" value="redeem_key" />
          <el-option label="设备配对" value="pair_code" />
          <el-option label="设备改名/解绑" value="device_unbind" />
          <el-option label="保存预设" value="preset_save" />
          <el-option label="修改密码" value="change_password" />
          <el-option label="绑定邮箱" value="bind_email" />
          <el-option label="发件配置" value="mail_settings" />
        </el-select>
        <el-input v-model="keyword" clearable placeholder="搜索操作详情" style="width:220px" @keyup.enter="onFilterChange" @clear="onFilterChange" />
        <div class="date-filter">
          <el-date-picker v-model="dates.start" value-format="YYYY-MM-DD" placeholder="开始日期" @change="onFilterChange" />
          <el-date-picker v-model="dates.end" value-format="YYYY-MM-DD" placeholder="结束日期" @change="onFilterChange" />
        </div>
        <el-button type="primary" plain @click="onFilterChange">查询</el-button>
        <el-button @click="resetFilters">重置</el-button>
      </div>

      <div class="mobile-items" v-loading="loading">
        <el-empty v-if="!state.items.length" :image-size="72" description="暂无记录" />
        <article v-for="row in state.items" :key="row.id">
          <small>{{ row.created_at }}</small>
          <el-tag :type="tagType(row.action)" size="small">{{ actionLabel(row.action) }}</el-tag>
          <p>{{ row.summary }}</p>
        </article>
      </div>
      <el-table class="desktop-list" :data="state.items" v-loading="loading" border stripe style="width: 100%;">
        <el-table-column prop="created_at" label="时间" width="160" />
        <el-table-column label="操作类型" width="140" align="center">
          <template #default="{ row }">
            <el-tag :type="tagType(row.action)" size="small">{{ actionLabel(row.action) }}</el-tag>
          </template>
        </el-table-column>
        <el-table-column prop="summary" label="操作详情" min-width="280" />
      </el-table>

      <div class="pagination-bar">
        <el-pagination
          v-model:current-page="pagination.page"
          v-model:page-size="pagination.pageSize"
          :page-sizes="[15, 30, 50]"
          :total="state.total"
          layout="total, sizes, prev, pager, next, jumper" :pager-count="5"
          background
          @size-change="onFilterChange"
          @current-change="loadLogs"
        />
      </div>
    </el-card>
  </div>
</template>

<script setup>
import { onMounted, reactive, ref } from 'vue'
import { ElMessage } from 'element-plus'
import { apiRequest } from '../api'

const dates = reactive({start:'',end:''})
const loading = ref(false)
const keyword = ref('')
const actionFilter = ref('all')
const pagination = reactive({ page: 1, pageSize: 15 })
const state = reactive({ items: [], total: 0 })

const LABELS = {
  publish_policy: '发布计划',
  send_command: '远程指令',
  sync_pause: '中断同步',
  sync_resume: '恢复同步',
  upload_asset: '上传素材',
  upload_zip: 'ZIP 导入',
  delete_asset: '删除素材',
  redeem_key: '兑换卡密',
  pair_code: '生成配对码',
  device_rename: '设备改名',
  device_unbind: '解绑设备',
  preset_save: '保存预设',
  change_password: '修改密码',
  mail_settings: '发件配置',
  bind_email: '绑定邮箱',
  admin_reset_password: '重置密码',
  admin_settings: '商业配置',
}

function actionLabel(act) {
  return LABELS[act] || act
}

function tagType(act) {
  if (act === 'send_command' || act === 'publish_policy') return 'primary'
  if (act === 'sync_pause' || act === 'delete_asset' || act === 'device_unbind') return 'warning'
  if (act === 'redeem_key' || act === 'sync_resume' || act === 'upload_zip') return 'success'
  return 'info'
}

async function loadLogs() {
  loading.value = true
  try {
    const qs = new URLSearchParams({
      start: dates.start || '',
      end: dates.end || '',
      page: String(pagination.page),
      page_size: String(pagination.pageSize),
      action: actionFilter.value,
      keyword: keyword.value.trim(),
    })
    const res = await apiRequest(`/api/v1/logs?${qs.toString()}`)
    state.items = res.items || []
    state.total = res.total || 0
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    loading.value = false
  }
}

function resetFilters() {
  dates.start = dates.end = ''
  keyword.value = ''
  actionFilter.value = 'all'
  onFilterChange()
}

function onFilterChange() {
  pagination.page = 1
  loadLogs()
}

onMounted(loadLogs)
</script>
