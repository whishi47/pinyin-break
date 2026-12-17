<template>
  <div class="auth-page">
    <el-card class="auth-box" shadow="hover">
      <div class="auth-brand">
        <span class="brand-logo"><el-icon><Reading /></el-icon></span>
        <div>
          <div style="font-size: 20px; font-weight: 700;">学习休息站</div>
          <div style="font-size: 13px; color: #6b7280;">家长云控台 · 手机电脑随时管控</div>
        </div>
      </div>

      <el-tabs v-model="activeTab" stretch @tab-change="onTabChange">
        <el-tab-pane label="家长登录" name="login" />
        <el-tab-pane label="注册账号" name="register" />
      </el-tabs>

      <el-form :model="form" label-position="top" @submit.prevent="onSubmit">
        <el-form-item label="账号（手机号或用户名）">
          <el-input v-model="form.username" placeholder="请输入账号" size="large" clearable />
        </el-form-item>
        <el-form-item label="密码">
          <el-input v-model="form.password" type="password" show-password placeholder="至少 6 位密码" size="large" />
        </el-form-item>
        <template v-if="activeTab === 'register'">
          <el-form-item label="确认密码">
            <el-input v-model="form.confirm" type="password" show-password placeholder="再次输入密码" size="large" />
          </el-form-item>
          <el-form-item label="激活卡密（选填，也可登录后兑换）">
            <el-input v-model="form.license_code" placeholder="PB-XXXX-XXXX-XXXX" size="large" clearable />
          </el-form-item>
        </template>
        <el-button type="primary" size="large" native-type="submit" :loading="submitting" style="width: 100%; margin-top: 6px;">
          {{ activeTab === 'login' ? '立即登录' : '注册并进入' }}
        </el-button>
      </el-form>

      <div style="margin-top: 18px; text-align: center;">
        <el-link type="primary" href="/download/setup">下载 Windows 孩子端安装包 (v2.4)</el-link>
      </div>
    </el-card>
  </div>
</template>

<script setup>
import { reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ElMessage } from 'element-plus'
import { apiRequest } from '../api'

const route = useRoute()
const router = useRouter()
const activeTab = ref(route.meta.authMode || 'login')
const submitting = ref(false)
const form = reactive({
  username: '',
  password: '',
  confirm: '',
  license_code: '',
})

watch(
  () => route.meta.authMode,
  (m) => {
    if (m) activeTab.value = m
  }
)

function onTabChange(tab) {
  router.replace(tab === 'login' ? '/login' : '/register')
}

async function onSubmit() {
  if (!form.username.trim() || !form.password) {
    ElMessage.warning('请填写账号和密码')
    return
  }
  submitting.value = true
  try {
    if (activeTab.value === 'login') {
      await apiRequest('/api/v1/auth/login', {
        method: 'POST',
        body: { username: form.username.trim(), password: form.password },
      })
      ElMessage.success('登录成功')
    } else {
      const res = await apiRequest('/api/v1/auth/register', {
        method: 'POST',
        body: {
          username: form.username.trim(),
          password: form.password,
          confirm: form.confirm,
          license_code: form.license_code.trim(),
        },
      })
      ElMessage.success(res.message || '注册成功')
    }
    router.push('/')
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    submitting.value = false
  }
}
</script>

<style scoped>
.auth-page {
  min-height: 100vh;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px;
  background: linear-gradient(135deg, #eff6ff 0%, #f8fafc 60%, #eef2ff 100%);
}
.auth-box {
  width: 100%;
  max-width: 430px;
  border-radius: 16px;
}
.auth-brand {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-bottom: 16px;
}
</style>
