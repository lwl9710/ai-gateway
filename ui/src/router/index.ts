import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'

const routes: RouteRecordRaw[] = [
  { path: '/', redirect: '/dashboard' },
  {
    path: '/dashboard',
    name: 'dashboard',
    component: () => import('../views/Dashboard.vue'),
    meta: { title: '总览', icon: 'SpeedometerOutline' },
  },
  {
    path: '/providers',
    name: 'providers',
    component: () => import('../views/Providers.vue'),
    meta: { title: '供应商', icon: 'ServerOutline' },
  },
  {
    path: '/keys',
    name: 'gateway-keys',
    component: () => import('../views/GatewayKeys.vue'),
    meta: { title: '网关密钥', icon: 'KeyOutline' },
  },
  {
    path: '/routing',
    name: 'routing',
    component: () => import('../views/Routing.vue'),
    meta: { title: '模型路由', icon: 'GitBranchOutline' },
  },
  {
    path: '/logs',
    name: 'logs',
    component: () => import('../views/Logs.vue'),
    meta: { title: '请求日志', icon: 'DocumentTextOutline' },
  },
  {
    path: '/usage',
    name: 'usage',
    component: () => import('../views/Usage.vue'),
    meta: { title: '用量统计', icon: 'BarChartOutline' },
  },
  {
    path: '/settings',
    name: 'settings',
    component: () => import('../views/Settings.vue'),
    meta: { title: '系统设置', icon: 'SettingsOutline' },
  },
]

const router = createRouter({
  history: createWebHistory(),
  routes,
})

export default router
