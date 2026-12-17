import { createRouter, createWebHistory } from 'vue-router'
import { authState, refreshMe } from './api'
import AuthView from './views/AuthView.vue'
import DashboardView from './views/DashboardView.vue'
import MaterialsView from './views/MaterialsView.vue'
import LogsView from './views/LogsView.vue'
import BillingView from './views/BillingView.vue'
import AdminView from './views/AdminView.vue'

const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: '/login', name: 'login', component: AuthView, meta: { guest: true, authMode: 'login' } },
    { path: '/register', name: 'register', component: AuthView, meta: { guest: true, authMode: 'register' } },
    { path: '/', name: 'dashboard', component: DashboardView, meta: { requiresAuth: true } },
    { path: '/materials', name: 'materials', component: MaterialsView, meta: { requiresAuth: true } },
    { path: '/logs', name: 'logs', component: LogsView, meta: { requiresAuth: true } },
    { path: '/billing', name: 'billing', component: BillingView, meta: { requiresAuth: true } },
    { path: '/admin', name: 'admin', component: AdminView, meta: { requiresAuth: true, requiresAdmin: true, tab: 'overview' } },
    { path: '/admin/keys', name: 'admin-keys', component: AdminView, meta: { requiresAuth: true, requiresAdmin: true, tab: 'keys' } },
    { path: '/admin/users', name: 'admin-users', component: AdminView, meta: { requiresAuth: true, requiresAdmin: true, tab: 'users' } },
    { path: '/admin/settings', name: 'admin-settings', component: AdminView, meta: { requiresAuth: true, requiresAdmin: true, tab: 'settings' } },
    { path: '/:pathMatch(.*)*', redirect: '/' },
  ],
})

router.beforeEach(async (to) => {
  if (!authState.loaded) {
    try {
      await refreshMe()
    } catch {
      // ignore network bootstrap error
    }
  }
  if (to.meta.requiresAuth && !authState.authenticated) {
    return { name: 'login' }
  }
  if (to.meta.guest && authState.authenticated) {
    return { name: 'dashboard' }
  }
  if (to.meta.requiresAdmin && authState.user?.role !== 'admin') {
    return { name: 'dashboard' }
  }
  return true
})

export default router
