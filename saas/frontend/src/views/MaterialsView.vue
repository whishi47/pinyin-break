<template>
  <div class="page-section">
    <el-card shadow="never">
      <div class="card-header">
        <div style="flex: 1; min-width: 240px;">
          <div class="card-title" style="margin-bottom: 8px;">
            <el-icon><FolderOpened /></el-icon>素材空间
          </div>
          <div style="display: flex; justify-content: space-between; font-size: 13px; margin-bottom: 6px;">
            <span>
              单文件上限 {{ ent.single_file_limit_text }}
              <span class="storage-backend"> · {{ authState.storageMode === 'oss' ? '阿里云 OSS + CDN' : '云服务器本地磁盘' }}</span>
            </span>
            <strong>{{ state.used_text }} / {{ state.quota_text }}</strong>
          </div>
          <el-progress :percentage="state.usage_pct" :status="state.usage_pct >= 90 ? 'exception' : ''" :stroke-width="10" :show-text="false" />
        </div>
        <div style="display: flex; gap: 8px; flex-wrap: wrap;">
          <el-button size="small" type="primary" plain @click="$router.push('/billing')">扩容空间</el-button>
          <el-button size="small" tag="a" href="/templates/pinyin.csv">拼音 CSV 模板</el-button>
          <el-button size="small" tag="a" href="/templates/questions.csv">通用问答模板</el-button>
        </div>
      </div>
    </el-card>

    <el-card v-if="ent.active" shadow="never">
      <div style="display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px;">
        <div>
          <div style="font-weight: 600; margin-bottom: 4px;">上传题库或视频</div>
          <el-text type="info" size="small">支持 CSV、MP4 或整套 ZIP。上传后自动去重，保留章节目录。</el-text>
        </div>
        <div style="display: flex; gap: 8px; flex-wrap: wrap;">
          <input ref="fileInput" type="file" accept=".csv,.mp4" multiple hidden @change="onFilesPicked" />
          <input ref="folderInput" type="file" webkitdirectory multiple hidden @change="onFilesPicked" />
          <input ref="zipInput" type="file" accept=".zip" hidden @change="onZipPicked" />
          <el-button type="primary" :disabled="uploading" @click="$refs.fileInput.click()">
            <el-icon><Upload /></el-icon>选择文件
          </el-button>
          <el-button type="primary" plain :disabled="uploading" @click="$refs.folderInput.click()">
            <el-icon><FolderAdd /></el-icon>上传文件夹
          </el-button>
          <el-button type="success" plain :disabled="uploading" @click="$refs.zipInput.click()">
            <el-icon><Box /></el-icon>上传 ZIP 压缩包
          </el-button>
          <el-button v-if="uploading" type="danger" @click="abortUpload">
            <el-icon><CircleClose /></el-icon>中断上传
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
          <el-tag size="small">{{ row.kind === 'video' ? '视频' : '题库' }} · {{ row.size_text }}</el-tag>
          <p>{{ row.name }}</p>
          <el-button type="danger" link :loading="deleting === row.id" @click="onDelete(row)">删除素材</el-button>
        </article>
      </div>
      <el-table class="desktop-list" :data="state.items" v-loading="loading" border stripe style="width: 100%;">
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
            <el-button type="danger" link size="small" :loading="deleting === row.id" @click="onDelete(row)">删除</el-button>
          </template>
        </el-table-column>
      </el-table>

      <div class="pagination-bar">
        <el-pagination
          v-model:current-page="pagination.page"
          v-model:page-size="pagination.pageSize"
          :page-sizes="[10, 20, 50]"
          :total="state.total"
          layout="total, sizes, prev, pager, next, jumper" :pager-count="5"
          background
          @size-change="onFilterChange"
          @current-change="loadAssets"
        />
      </div>
    </el-card>

    <!-- ZIP Import Report Dialog -->
    <el-dialog v-model="zipReportDialog" title="ZIP 压缩包导入结果" width="min(560px, 94vw)">
      <div v-if="zipReport">
        <el-alert
          :type="zipReport.failed.length ? 'warning' : 'success'"
          :closable="false"
          :title="`成功导入 ${zipReport.succeeded.length} 个，失败 ${zipReport.failed.length} 个，忽略非素材文件 ${zipReport.skipped_count} 个`"
          style="margin-bottom: 12px;"
        />
        <div v-if="zipReport.failed.length">
          <div style="font-weight: 600; margin-bottom: 6px; color: #dc2626;">未导入条目：</div>
          <el-table :data="zipReport.failed" size="small" border max-height="240">
            <el-table-column prop="name" label="文件名" min-width="180" show-overflow-tooltip />
            <el-table-column prop="error" label="原因" min-width="200" />
          </el-table>
        </div>
      </div>
      <template #footer>
        <el-button type="primary" @click="zipReportDialog = false">确定</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<script setup>
import { computed, onMounted, reactive, ref } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { apiRequest, authState, createUploadTask, refreshMe } from '../api'

const dates = reactive({start:'',end:''})
const loading = ref(false)
const deleting = ref(null)
const uploading = ref(false)
const uploadPercent = ref(0)
const uploadStatusText = ref('')
const zipReportDialog = ref(false)
const zipReport = ref(null)

let activeAbort = null
let cancelQueue = false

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

function abortUpload() {
  cancelQueue = true
  if (activeAbort) {
    activeAbort()
    activeAbort = null
  }
  ElMessage.warning('已中断上传任务')
}

async function loadAssets() {
  loading.value = true
  try {
    const qs = new URLSearchParams({
      start: dates.start || '',
      end: dates.end || '',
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

function resetFilters() {
  dates.start = dates.end = ''
  filters.kind = 'all'
  filters.keyword = ''
  onFilterChange()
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
  cancelQueue = false
  let okCount = 0
  let lastErr = ''
  for (let i = 0; i < files.length; i++) {
    if (cancelQueue) break
    const file = files[i]
    const name = file.webkitRelativePath || file.name
    uploadPercent.value = 0
    uploadStatusText.value = `正在上传 (${i + 1}/${files.length})：${name}`
    const task = createUploadTask('/api/v1/assets/upload', file, name, (p) => {
      uploadPercent.value = p
    })
    activeAbort = task.abort
    try {
      await task.promise
      okCount++
    } catch (err) {
      if (err.message === 'UPLOAD_ABORTED') break
      lastErr = `${name}：${err.message}`
    } finally {
      activeAbort = null
    }
  }
  uploading.value = false
  if (okCount > 0) {
    ElMessage.success(`上传完成：成功 ${okCount} 个${lastErr ? '，部分失败：' + lastErr : ''}`)
  } else if (!cancelQueue) {
    ElMessage.error(lastErr || '上传失败')
  }
  await refreshMe()
  await loadAssets()
}

async function onZipPicked(evt) {
  const file = evt.target.files?.[0]
  evt.target.value = ''
  if (!file) return
  if (!/\.zip$/i.test(file.name)) {
    ElMessage.warning('请选择 .zip 格式压缩包')
    return
  }
  uploading.value = true
  cancelQueue = false
  uploadPercent.value = 0
  uploadStatusText.value = `正在上传并解析压缩包：${file.name}（上传 100% 后服务端会自动解压校验）`
  const task = createUploadTask('/api/v1/assets/upload-zip', file, file.name, (p) => {
    uploadPercent.value = p
    if (p >= 100) {
      uploadStatusText.value = `压缩包已传完，服务端正在解压并写入素材库：${file.name}...`
    }
  })
  activeAbort = task.abort
  try {
    const res = await task.promise
    zipReport.value = res
    if (res.failed?.length) {
      zipReportDialog.value = true
    } else {
      ElMessage.success(res.message)
    }
  } catch (err) {
    if (err.message !== 'UPLOAD_ABORTED') {
      ElMessage.error(err.message)
    }
  } finally {
    activeAbort = null
    uploading.value = false
  }
  await refreshMe()
  await loadAssets()
}

async function onDelete(row) {
  if (deleting.value !== null) return
  deleting.value = row.id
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
  } finally {
    deleting.value = null
  }
}

onMounted(async () => {
  await refreshMe()
  await loadAssets()
})
</script>
