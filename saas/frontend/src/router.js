import { createRouter, createWebHistory } from 'vue-router'
import { authState, refreshMe } from './api'
import LandingView from './views/LandingView.vue'
const AuthView = () => import('./views/AuthView.vue')
const DashboardView = () => import('./views/DashboardView.vue')
const MaterialsView = () => import('./views/MaterialsView.vue')
const LogsView = () => import('./views/LogsView.vue')
const BillingView = () => import('./views/BillingView.vue')
const AdminView = () => import('./views/AdminView.vue')

const router = createRouter({
  history: createWebHistory(),
  scrollBehavior: () => ({ top: 0 }),
  routes: [
    { path: '/', name: 'home', component: LandingView, meta: { public: true } },
    { path: '/forgot', name: 'forgot', component: AuthView, meta: { guest: true, authMode: 'forgot' } },
    { path: '/login', name: 'login', component: AuthView, meta: { guest: true, authMode: 'login' } },
    { path: '/register', name: 'register', component: AuthView, meta: { guest: true, authMode: 'register' } },
    { path: '/dashboard', name: 'dashboard', component: DashboardView, meta: { requiresAuth: true } },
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
