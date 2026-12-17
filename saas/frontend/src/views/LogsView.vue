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
        <el-select v-model="actionFilter" style="width: 190px;" @change="onFilterChange">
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
        </el-select>
      </div>

      <el-table :data="state.items" v-loading="loading" border stripe style="width: 100%;">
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
          layout="total, sizes, prev, pager, next"
          background
          @size-change="loadLogs"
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

const loading = ref(false)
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
      page: String(pagination.page),
      page_size: String(pagination.pageSize),
      action: actionFilter.value,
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

function onFilterChange() {
  pagination.page = 1
  loadLogs()
}

onMounted(loadLogs)
</script>
