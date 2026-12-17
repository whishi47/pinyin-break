<template>
  <div v-if="!authState.authenticated" class="guest-root">
    <router-view />
  </div>

  <el-container v-else class="app-shell">
    <el-aside width="220px" class="app-aside desktop-aside">
      <div class="brand-box">
        <span class="brand-logo"><el-icon><Reading /></el-icon></span>
        <span>学习休息站</span>
      </div>
      <el-menu :default-active="activeMenu" router style="border-right: none; flex: 1;">
        <el-menu-item index="/">
          <el-icon><Monitor /></el-icon>
          <span>家庭控制台</span>
        </el-menu-item>
        <el-menu-item index="/materials">
          <el-icon><FolderOpened /></el-icon>
          <span>学习素材库</span>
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
          </el-sub-menu>
        </template>
      </el-menu>
      <div style="padding: 14px; border-top: 1px solid #f0f2f5;">
        <el-button type="primary" plain style="width: 100%;" @click="downloadInstaller">
          <el-icon><Download /></el-icon>下载孩子端 2.4
        </el-button>
      </div>
    </el-aside>

    <el-drawer v-model="drawerOpen" direction="ltr" size="240px" :with-header="false">
      <div class="brand-box">
        <span class="brand-logo"><el-icon><Reading /></el-icon></span>
        <span>学习休息站</span>
      </div>
      <el-menu :default-active="activeMenu" router @select="drawerOpen = false" style="border-right: none;">
        <el-menu-item index="/">
          <el-icon><Monitor /></el-icon>
          <span>家庭控制台</span>
        </el-menu-item>
        <el-menu-item index="/materials">
          <el-icon><FolderOpened /></el-icon>
          <span>学习素材库</span>
        </el-menu-item>
        <template v-if="isAdmin">
          <el-menu-item index="/admin"><el-icon><DataAnalysis /></el-icon><span>管理概览与制卡</span></el-menu-item>
          <el-menu-item index="/admin/keys"><el-icon><Ticket /></el-icon><span>卡密管理</span></el-menu-item>
          <el-menu-item index="/admin/users"><el-icon><User /></el-icon><span>用户与配额</span></el-menu-item>
        </template>
      </el-menu>
      <div style="padding: 14px;">
        <el-button type="primary" plain style="width: 100%;" @click="downloadInstaller">
          <el-icon><Download /></el-icon>下载孩子端 2.4
        </el-button>
      </div>
    </el-drawer>

    <el-container direction="vertical">
      <el-header class="app-header">
        <div class="header-left">
          <el-button class="mobile-menu-btn" circle @click="drawerOpen = true">
            <el-icon><Menu /></el-icon>
          </el-button>
          <el-tag :type="authState.user?.entitlement?.active ? 'success' : 'warning'" effect="light">
            {{ authState.user?.entitlement?.tier_label || '未激活' }}
          </el-tag>
          <el-tag v-if="isAdmin" type="danger" effect="plain">管理员</el-tag>
        </div>
        <div class="header-right">
          <el-text type="info" size="small">{{ authState.user?.username }}</el-text>
          <el-button size="small" @click="onLogout">退出</el-button>
        </div>
      </el-header>

      <el-main class="app-main">
        <router-view />
      </el-main>
    </el-container>
  </el-container>
</template>

<script setup>
import { computed, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ElMessage } from 'element-plus'
import { apiRequest, authState } from './api'

const route = useRoute()
const router = useRouter()
const drawerOpen = ref(false)

const isAdmin = computed(() => authState.user?.role === 'admin')
const activeMenu = computed(() => route.path)

function downloadInstaller() {
  window.location.href = '/download/setup'
}

async function onLogout() {
  try {
    await apiRequest('/api/v1/auth/logout', { method: 'POST' })
    authState.authenticated = false
    authState.user = null
    ElMessage.success('已退出登录')
    router.push('/login')
  } catch (err) {
    ElMessage.error(err.message)
  }
}
</script>
