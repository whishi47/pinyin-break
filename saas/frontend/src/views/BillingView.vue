<template>
  <div class="page-section">
    <!-- Current Account Entitlement -->
    <el-card shadow="never">
      <div class="card-header">
        <div>
          <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 6px;">
            <span class="card-title"><el-icon><ShoppingCart /></el-icon>套餐升级与存储扩容</span>
            <el-tag :type="ent.active ? 'success' : 'warning'" effect="dark">{{ ent.tier_label }}</el-tag>
            <el-tag v-if="ent.addon_text" type="primary" effect="plain">含扩容 {{ ent.addon_text }}</el-tag>
          </div>
          <el-text type="info" size="small">
            当前已用 {{ user?.used_text || '0 MB' }} / 总空间 {{ ent.quota_text || '0 MB' }} · 单文件上限 {{ ent.single_file_limit_text || '0 MB' }} · 可绑 {{ ent.max_devices || 0 }} 台设备
          </el-text>
        </div>
        <div style="display: flex; gap: 8px; flex-wrap: wrap;">
          <el-input v-model="redeemCode" placeholder="已有卡密？直接输入兑换 (PB-XXXX-...)" style="width: 260px;" clearable />
          <el-button type="primary" :loading="redeeming" @click="onRedeem">立即兑换卡密</el-button>
        </div>
      </div>
    </el-card>

    <el-alert type="success" :closable="false"
      title="所有进阶版、Plus 版和空间扩容卡均自动包含基础版永久买断权益，无需先买基础版；年卡到期后自动保底基础版 500MB，已上传素材和学习端本地学习不受影响。" />

    <!-- Commercial Pricing Cards -->
    <el-row :gutter="16">
      <el-col :xs="24" :sm="12" :lg="6" v-for="plan in plans" :key="plan.id" style="margin-bottom: 14px;">
        <el-card shadow="hover" :class="['pricing-card', { featured: plan.featured }]">
          <div style="display: flex; justify-content: space-between; align-items: center; margin-bottom: 8px;">
            <h3 style="margin: 0;">{{ plan.name }}</h3>
            <el-tag v-if="plan.badge" :type="plan.featured ? 'primary' : 'success'" size="small">{{ plan.badge }}</el-tag>
          </div>
          <div class="plan-price">{{ plan.price }}</div>
          <p class="plan-desc">{{ plan.desc }}</p>
          <ul class="plan-features">
            <li v-for="f in plan.features" :key="f">✓ {{ f }}</li>
          </ul>
          <el-button :type="plan.featured ? 'primary' : 'default'" style="width: 100%; margin-top: 12px;" @click="openBuyDialog(plan)">
            {{ plan.btnText }}
          </el-button>
        </el-card>
      </el-col>
    </el-row>

    <!-- Redemption History -->
    <el-card shadow="never">
      <template #header>
        <div class="card-title"><el-icon><Ticket /></el-icon>我的卡密兑换记录</div>
      </template>
      <el-empty v-if="!history.length" description="暂无兑换记录" />
      <el-table v-else :data="history" border stripe style="width: 100%;">
        <el-table-column prop="used_at" label="兑换时间" width="160" />
        <el-table-column prop="code" label="卡密" min-width="180" />
        <el-table-column prop="key_type_label" label="套餐类型" min-width="220" />
        <el-table-column label="额度 / 时长" width="140">
          <template #default="{ row }">
            {{ row.quota_text }} / {{ row.duration_days === 0 ? '永久' : row.duration_days + '天' }}
          </template>
        </el-table-column>
      </el-table>
    </el-card>

    <!-- Buy Dialog -->
    <el-dialog v-model="buyDialog" :title="`购买 / 升级：${chosenPlan?.name || ''}`" width="min(480px, 94vw)">
      <div style="display: flex; flex-direction: column; gap: 12px;">
        <el-descriptions :column="1" border size="small">
          <el-descriptions-item label="所选方案">{{ chosenPlan?.name }}</el-descriptions-item>
          <el-descriptions-item label="参考价格">
            <strong style="color: #409eff;">{{ chosenPlan?.price }}</strong>
          </el-descriptions-item>
          <el-descriptions-item label="客服与购卡">{{ store.contact_text }}</el-descriptions-item>
        </el-descriptions>

        <div style="background: #f8fafc; padding: 12px; border-radius: 8px; white-space: pre-line; font-size: 13px; color: #475569;">
          {{ store.buy_guide }}
        </div>

        <el-button v-if="store.buy_url" type="primary" size="large" tag="a" :href="store.buy_url" target="_blank" rel="noopener">
          前往官方店铺下单购卡 →
        </el-button>
      </div>
      <template #footer>
        <el-button @click="buyDialog = false">我知道了</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import { ElMessage } from 'element-plus'
import { apiRequest, authState, refreshMe } from '../api'

const redeemCode = ref('')
const redeeming = ref(false)
const history = ref([])
const buyDialog = ref(false)
const chosenPlan = ref(null)

const user = computed(() => authState.user)
const ent = computed(() => authState.user?.entitlement || { active: false, tier_label: '未激活' })
const store = computed(() => authState.store || {})

const plans = computed(() => [
  {
    id: 'basic',
    name: '基础版（买断）',
    badge: '入门首选',
    price: store.value.price_basic || '¥29.9 / 永久买断',
    desc: '一次买断永久使用，适合主要用内置拼音/AI启蒙+少量自传资料的家庭',
    features: ['500 MB 云端素材空间', '单文件最大 100 MB', '绑定 1 台孩子电脑', '全部内置题库 + 15 课 AI 启蒙'],
    btnText: '购买基础版',
    featured: false,
  },
  {
    id: 'pro',
    name: '进阶版（年卡）',
    badge: '最受欢迎',
    price: store.value.price_pro || '¥49 / 年',
    desc: '自动包含基础版永久买断，轻松上传整套英语/拼音/科普系列课程视频',
    features: ['2 GB 云端素材空间', '单文件最大 300 MB', '绑定 2 台孩子电脑', '支持 ZIP 压缩包整套导入'],
    btnText: '升级进阶版',
    featured: true,
  },
  {
    id: 'plus',
    name: 'Plus 版（年卡）',
    badge: '大空间多娃',
    price: store.value.price_plus || '¥99 / 年',
    desc: '自动包含基础版永久买断，面向重度视频课程与多台孩子电脑家庭',
    features: ['10 GB 云端素材空间', '单文件最大 512 MB', '绑定 3 台孩子电脑', '到期自动保底基础买断版'],
    btnText: '升级 Plus 版',
    featured: false,
  },
  {
    id: 'addon',
    name: '存储扩容加油包',
    badge: '按需叠加',
    price: `${store.value.price_addon_2g || '¥19/年'} (+2GB) · ${store.value.price_addon_5g || '¥39/年'} (+5GB)`,
    desc: '空间不够时随时叠加，同样自动包含基础激活并放宽单文件上限至 512 MB',
    features: ['+2 GB 或 +5 GB 灵活叠加', '单文件最高放宽至 512 MB', '学习端本地缓存只拉一次', '支持多张扩容卡累计叠加'],
    btnText: '购买扩容包',
    featured: false,
  },
])

function openBuyDialog(plan) {
  chosenPlan.value = plan
  buyDialog.value = true
}

async function loadHistory() {
  try {
    const res = await apiRequest('/api/v1/billing/history')
    history.value = res.items || []
    if (res.store) authState.store = { ...authState.store, ...res.store }
  } catch (err) {
    ElMessage.error(err.message)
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
    await loadHistory()
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    redeeming.value = false
  }
}

onMounted(async () => {
  await refreshMe()
  await loadHistory()
})
</script>

<style scoped>
.pricing-card {
  height: 100%;
  display: flex;
  flex-direction: column;
  border-radius: 12px;
}
.pricing-card.featured {
  border-color: #409eff;
  box-shadow: 0 4px 16px rgba(64, 158, 255, 0.14);
}
.plan-price {
  font-size: 20px;
  font-weight: 800;
  color: #1677ff;
  margin-bottom: 6px;
}
.plan-desc {
  font-size: 13px;
  color: #64748b;
  min-height: 40px;
  margin: 0 0 10px;
}
.plan-features {
  list-style: none;
  padding: 0;
  margin: 0;
  font-size: 13px;
  color: #334155;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
</style>
