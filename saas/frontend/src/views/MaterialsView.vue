<template>
  <div class="page-section">
    <el-card shadow="never">
      <div class="card-header">
        <div style="flex: 1; min-width: 240px;">
          <div class="card-title" style="margin-bottom: 8px;">
            <el-icon><FolderOpened /></el-icon>学习素材库与存储配额
          </div>
          <div style="display: flex; justify-content: space-between; font-size: 13px; margin-bottom: 6px;">
            <span>
              单文件上限 {{ ent.single_file_limit_text }} ·
              存储后端：{{ authState.storageMode === 'oss' ? '阿里云 OSS + CDN' : '云服务器本地磁盘' }}
            </span>
            <strong>{{ state.used_text }} / {{ state.quota_text }}</strong>
          </div>
          <el-progress :percentage="state.usage_pct" :status="state.usage_pct >= 90 ? 'exception' : ''" :stroke-width="10" :show-text="false" />
        </div>
        <div style="display: flex; gap: 8px; flex-wrap: wrap;">
          <el-button size="small" tag="a" href="/templates/pinyin.csv">拼音 CSV 模板</el-button>
          <el-button size="small" tag="a" href="/templates/questions.csv">通用问答模板</el-button>
        </div>
      </div>
    </el-card>

    <el-card v-if="ent.active" shadow="never">
      <div style="display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px;">
        <div>
          <div style="font-weight: 600; margin-bottom: 4px;">批量上传 CSV 题库或 MP4 视频</div>
          <el-text type="info" size="small">上传后孩子端自动拉取到本地缓存，空间不足可删除旧素材释放配额。</el-text>
        </div>
        <div style="display: flex; gap: 8px; flex-wrap: wrap;">
          <input ref="fileInput" type="file" accept=".csv,.mp4" multiple hidden @change="onFilesPicked" />
          <input ref="folderInput" type="file" webkitdirectory multiple hidden @change="onFilesPicked" />
          <el-button type="primary" :loading="uploading" @click="$refs.fileInput.click()">
            <el-icon><Upload /></el-icon>选择文件上传
          </el-button>
          <el-button type="primary" plain :loading="uploading" @click="$refs.folderInput.click()">
            <el-icon><FolderAdd /></el-icon>上传整个文件夹
          </el-button>
        </div>
      </div>
      <div v-if="uploading" style="margin-top: 14px;">
        <div style="font-size: 13px; margin-bottom: 6px;">{{ uploadStatusText }}</div>
        <el-progress :percentage="uploadPercent" striped striped-flow />
      </div>
    </el-card>

    <el-card shadow="never">
      <div class="filter-bar">
        <el-radio-group v-model="filters.kind" @change="onFilterChange">
          <el-radio-button value="all">全部素材</el-radio-button>
          <el-radio-button value="video">MP4 视频</el-radio-button>
          <el-radio-button value="bank">CSV 题库</el-radio-button>
        </el-radio-group>
        <el-input
          v-model="filters.keyword"
          placeholder="搜索素材名称..."
          clearable
          style="width: 240px;"
          @keyup.enter="onFilterChange"
          @clear="onFilterChange"
        />
        <el-button type="primary" plain @click="onFilterChange">查询</el-button>
      </div>

      <el-table :data="state.items" v-loading="loading" border stripe style="width: 100%;">
        <el-table-column prop="name" label="素材名称 / 相对路径" min-width="260" show-overflow-tooltip />
        <el-table-column label="类型" width="100" align="center">
          <template #default="{ row }">
            <el-tag :type="row.kind === 'video' ? 'primary' : 'success'" size="small">
              {{ row.kind === 'video' ? '视频' : '题库' }}
            </el-tag>
          </template>
        </el-table-column>
        <el-table-column prop="size_text" label="大小" width="110" align="right" />
        <el-table-column prop="created_at" label="上传时间" width="155" />
        <el-table-column label="操作" width="100" align="center" fixed="right">
          <template #default="{ row }">
            <el-button type="danger" link size="small" @click="onDelete(row)">删除</el-button>
          </template>
        </el-table-column>
      </el-table>

      <div class="pagination-bar">
        <el-pagination
          v-model:current-page="pagination.page"
          v-model:page-size="pagination.pageSize"
          :page-sizes="[10, 20, 50]"
          :total="state.total"
          layout="total, sizes, prev, pager, next"
          background
          @size-change="loadAssets"
          @current-change="loadAssets"
        />
      </div>
    </el-card>
  </div>
</template>

<script setup>
import { computed, onMounted, reactive, ref } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { apiRequest, authState, refreshMe, uploadAssetFile } from '../api'

const loading = ref(false)
const uploading = ref(false)
const uploadPercent = ref(0)
const uploadStatusText = ref('')
const fileInput = ref(null)
const folderInput = ref(null)

const filters = reactive({ kind: 'all', keyword: '' })
const pagination = reactive({ page: 1, pageSize: 10 })
const state = reactive({
  items: [],
  total: 0,
  used_text: '0 MB',
  quota_text: '0 MB',
  usage_pct: 0,
})

const ent = computed(() => authState.user?.entitlement || { active: false, single_file_limit_text: '0 MB' })

async function loadAssets() {
  loading.value = true
  try {
    const qs = new URLSearchParams({
      page: String(pagination.page),
      page_size: String(pagination.pageSize),
      kind: filters.kind,
      keyword: filters.keyword.trim(),
    })
    const data = await apiRequest(`/api/v1/assets?${qs.toString()}`)
    state.items = data.items || []
    state.total = data.total || 0
    state.used_text = data.used_text
    state.quota_text = data.quota_text
    state.usage_pct = data.usage_pct
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    loading.value = false
  }
}

function onFilterChange() {
  pagination.page = 1
  loadAssets()
}

async function onFilesPicked(evt) {
  const files = [...(evt.target.files || [])]
    .filter((f) => /\.(csv|mp4)$/i.test(f.name))
    .sort((a, b) => ((a.webkitRelativePath || a.name) < (b.webkitRelativePath || b.name) ? -1 : 1))
  evt.target.value = ''
  if (!files.length) {
    ElMessage.warning('未找到有效的 CSV 或 MP4 文件')
    return
  }
  uploading.value = true
  let okCount = 0
  let lastErr = ''
  for (let i = 0; i < files.length; i++) {
    const file = files[i]
    const name = file.webkitRelativePath || file.name
    uploadPercent.value = 0
    uploadStatusText.value = `正在上传 (${i + 1}/${files.length})：${name}`
    try {
      await uploadAssetFile(file, name, (p) => {
        uploadPercent.value = p
      })
      okCount++
    } catch (err) {
      lastErr = `${name}：${err.message}`
    }
  }
  uploading.value = false
  if (okCount > 0) {
    ElMessage.success(`上传完成：成功 ${okCount} 个${lastErr ? '，部分失败：' + lastErr : ''}`)
  } else {
    ElMessage.error(lastErr || '上传失败')
  }
  await refreshMe()
  await loadAssets()
}

async function onDelete(row) {
  try {
    await ElMessageBox.confirm(`确定删除「${row.name}」并释放 ${row.size_text} 云存储空间？`, '删除素材', {
      type: 'warning',
      confirmButtonText: '确认删除',
      cancelButtonText: '取消',
    })
    const res = await apiRequest(`/api/v1/assets/${row.id}`, { method: 'DELETE' })
    ElMessage.success(res.message)
    await refreshMe()
    await loadAssets()
  } catch (err) {
    if (err !== 'cancel') ElMessage.error(err.message || '删除失败')
  }
}

onMounted(async () => {
  await refreshMe()
  await loadAssets()
})
</script>
