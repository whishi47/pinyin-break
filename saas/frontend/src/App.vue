<template>
  <div v-if="route.meta.public || !authState.authenticated" class="guest-root">
    <router-view v-if="!route.meta.requiresAuth" />
  </div>

  <el-container v-else class="app-shell">
    <el-aside width="224px" class="app-aside desktop-aside">
      <div class="brand-box">
        <span class="brand-logo"><el-icon><Reading /></el-icon></span>
        <span>学习休息站</span>
      </div>
      <el-menu :default-active="activeMenu" router style="border-right: none; flex: 1;">
        <el-menu-item index="/dashboard">
          <el-icon><Monitor /></el-icon>
          <span>家庭控制台</span>
        </el-menu-item>
        <el-menu-item index="/materials">
          <el-icon><FolderOpened /></el-icon>
          <span>学习素材库</span>
        </el-menu-item>
        <el-menu-item index="/logs">
          <el-icon><List /></el-icon>
          <span>操作记录</span>
        </el-menu-item>
        <el-menu-item index="/billing">
          <el-icon><ShoppingCart /></el-icon>
          <span>套餐升级与扩容</span>
        </el-menu-item>
        <template v-if="isAdmin">
          <el-sub-menu index="admin-group">
            <template #title>
              <el-icon><Setting /></el-icon>
              <span>管理员后台</span>
            </template>
            <el-menu-item index="/admin">概览与制卡</el-menu-item>
            <el-menu-item index="/admin/keys">卡密管理</el-menu-item>
            <el-menu-item index="/admin/users">用户与配额</el-menu-item>
            <el-menu-item index="/admin/settings">站点与邮箱设置</el-menu-item>
          </el-sub-menu>
        </template>
      </el-menu>
      <div style="padding: 14px; border-top: 1px solid #f0f2f5;">
        <el-button type="primary" plain style="width: 100%;" @click="downloadInstaller">
          <el-icon><Download /></el-icon>下载学习端
        </el-button>
      </div>
    </el-aside>

    <el-drawer v-model="drawerOpen" direction="ltr" size="240px" :with-header="false">
      <div class="brand-box">
        <span class="brand-logo"><el-icon><Reading /></el-icon></span>
        <span>学习休息站</span>
      </div>
      <el-menu :default-active="activeMenu" router @select="drawerOpen = false" style="border-right: none;">
        <el-menu-item index="/dashboard"><el-icon><Monitor /></el-icon><span>家庭控制台</span></el-menu-item>
        <el-menu-item index="/materials"><el-icon><FolderOpened /></el-icon><span>学习素材库</span></el-menu-item>
        <el-menu-item index="/logs"><el-icon><List /></el-icon><span>操作记录</span></el-menu-item>
        <el-menu-item index="/billing"><el-icon><ShoppingCart /></el-icon><span>套餐升级与扩容</span></el-menu-item>
        <template v-if="isAdmin">
          <el-menu-item index="/admin"><el-icon><DataAnalysis /></el-icon><span>管理概览与制卡</span></el-menu-item>
          <el-menu-item index="/admin/keys"><el-icon><Ticket /></el-icon><span>卡密管理</span></el-menu-item>
          <el-menu-item index="/admin/users"><el-icon><User /></el-icon><span>用户与配额</span></el-menu-item>
          <el-menu-item index="/admin/settings"><el-icon><Setting /></el-icon><span>站点与邮箱设置</span></el-menu-item>
        </template>
      </el-menu>
      <div style="padding: 14px;">
        <el-button type="primary" plain style="width: 100%;" @click="downloadInstaller">
          <el-icon><Download /></el-icon>下载学习端
        </el-button>
      </div>
    </el-drawer>

    <el-container direction="vertical">
      <el-header class="app-header">
        <div class="header-left">
          <el-button class="mobile-menu-btn" circle @click="drawerOpen = true">
            <el-icon><Menu /></el-icon>
          </el-button>
          <strong class="mobile-title">{{ pageTitle }}</strong>
          <el-tag :type="authState.user?.entitlement?.active ? 'success' : 'warning'" effect="light" style="cursor:pointer;" @click="$router.push('/billing')">
            {{ authState.user?.entitlement?.tier_label || '未激活' }}
          </el-tag>
          <el-tag v-if="isAdmin" type="danger" effect="plain">管理员</el-tag>
        </div>
        <div class="header-right">
          <el-text type="info" size="small">{{ authState.user?.email || authState.user?.username }}</el-text>
          <el-button size="small" plain @click="openPasswordDialog">账号安全</el-button>
          <el-button size="small" @click="onLogout">退出</el-button>
        </div>
      </el-header>

      <el-main class="app-main">
        <el-alert
          v-if="authState.store?.announcement"
          :title="authState.store.announcement"
          type="info"
          show-icon
          style="margin-bottom: 14px;"
        />
        <router-view />
      </el-main>
    </el-container>

    <nav class="mobile-nav" aria-label="家长端导航">
      <router-link v-for="item in navigation" :key="item.path" :to="item.path">
        <el-icon><component :is="item.icon"/></el-icon>{{ item.label }}
      </router-link>
    </nav>
    <el-dialog v-model="pwDialog" title="账号安全" destroy-on-close width="min(420px, 92vw)">
      <EmailBind/>
      <h3>修改登录密码</h3>
      <el-form :model="pwForm" label-position="top">
        <el-form-item label="当前密码">
          <el-input v-model="pwForm.old_password" type="password" show-password placeholder="请输入原密码" />
        </el-form-item>
        <el-form-item label="新密码（至少 6 位）">
          <el-input v-model="pwForm.new_password" type="password" show-password placeholder="请输入新密码" />
        </el-form-item>
        <el-form-item label="确认新密码">
          <el-input v-model="pwForm.confirm_password" type="password" show-password placeholder="再次输入新密码" />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="pwDialog = false">取消</el-button>
        <el-button type="primary" :loading="savingPw" @click="onChangePassword">确认修改</el-button>
      </template>
    </el-dialog>
  </el-container>
</template>

<script setup>
import { computed, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ElMessage } from 'element-plus'
import { apiRequest, authState, refreshMe } from './api'
import EmailBind from './components/EmailBind.vue'

const navigation = [
  {path:'/dashboard',icon:'Monitor',label:'设备'},
  {path:'/materials',icon:'FolderOpened',label:'素材'},
  {path:'/logs',icon:'List',label:'记录'},
  {path:'/billing',icon:'Wallet',label:'套餐'},
]

const route = useRoute()
const pageTitle = computed(() => route.path === '/dashboard' ? '家庭控制台'
  : navigation.find(item => item.path === route.path)?.label || '管理后台')
const router = useRouter()
const drawerOpen = ref(false)
const pwDialog = ref(false)
const savingPw = ref(false)
const pwForm = reactive({ old_password: '', new_password: '', confirm_password: '' })

const isAdmin = computed(() => authState.user?.role === 'admin')
const activeMenu = computed(() => route.path)

function downloadInstaller() {
  window.location.href = '/download/setup'
}

function openPasswordDialog() {
  pwForm.old_password = ''
  pwForm.new_password = ''
  pwForm.confirm_password = ''
  pwDialog.value = true
}

async function onChangePassword() {
  if (!pwForm.old_password || !pwForm.new_password) {
    ElMessage.warning('请填写完整密码信息')
    return
  }
  savingPw.value = true
  try {
    const res = await apiRequest('/api/v1/auth/password', {
      method: 'POST',
      body: { ...pwForm },
    })
    ElMessage.success(res.message)
    pwDialog.value = false
  } catch (err) {
    ElMessage.error(err.message)
  } finally {
    savingPw.value = false
  }
}

async function onLogout() {
  try {
    await apiRequest('/api/v1/auth/logout', { method: 'POST' })
    authState.authenticated = false
    authState.user = null
    authState.csrf = ''
    await refreshMe()
    ElMessage.success('已退出登录')
    router.push('/login')
  } catch (err) {
    ElMessage.error(err.message)
  }
}
</script>
