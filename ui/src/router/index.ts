import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'

// 路由元信息类型扩展
declare module 'vue-router' {
  interface RouteMeta {
    title?: string
    icon?: string
    /** 侧边栏分组：概览 / 接入配置 / 运行数据 / 系统 */
    section?: 'overview' | 'config' | 'data' | 'system'
    order?: number
    description?: string
  }
}

const routes: RouteRecordRaw[] = [
  { path: '/', redirect: '/dashboard' },
  { path: '/usage', redirect: '/dashboard' }, // 已并入总览
  {
    path: '/dashboard',
    name: 'dashboard',
    component: () => import('../views/Dashboard.vue'),
    meta: {
      title: '总览',
      icon: 'SpeedometerOutline',
      section: 'overview',
      order: 1,
      description: '流量、用量与请求趋势',
    },
  },
  {
    path: '/logs',
    name: 'logs',
    component: () => import('../views/Logs.vue'),
    meta: {
      title: '请求日志',
      icon: 'DocumentTextOutline',
      section: 'data',
      order: 1,
      description: '每一次网关请求的记录',
    },
  },
  {
    path: '/subscription',
    name: 'subscription',
    component: () => import('../views/Subscription.vue'),
    meta: {
      title: '订阅用量',
      icon: 'BarChartOutline',
      section: 'data',
      order: 2,
      description: 'OpenCode Go 账号与用量实时查询',
    },
  },
  {
    path: '/providers',
    name: 'providers',
    component: () => import('../views/Providers.vue'),
    meta: {
      title: '供应商',
      icon: 'ServerOutline',
      section: 'config',
      order: 1,
      description: '上游账号与密钥池',
    },
  },
  {
    path: '/routing',
    name: 'routing',
    component: () => import('../views/Routing.vue'),
    meta: {
      title: '模型路由',
      icon: 'GitBranchOutline',
      section: 'config',
      order: 2,
      description: '模型别名与故障转移',
    },
  },
  {
    path: '/keys',
    name: 'gateway-keys',
    component: () => import('../views/GatewayKeys.vue'),
    meta: {
      title: '网关密钥',
      icon: 'KeyOutline',
      section: 'config',
      order: 3,
      description: '客户端调用网关的凭证',
    },
  },
  {
    path: '/environments',
    name: 'environments',
    component: () => import('../views/Environments.vue'),
    meta: {
      title: '环境管理',
      icon: 'HardwareChipOutline',
      section: 'config',
      order: 4,
      description: '出站请求头环境（User-Agent / 厂商头）',
    },
  },
  {
    path: '/settings',
    name: 'settings',
    component: () => import('../views/Settings.vue'),
    meta: {
      title: '系统设置',
      icon: 'SettingsOutline',
      section: 'system',
      order: 1,
      description: '网络、日志与诊断',
    },
  },
  {
    path: '/storage',
    name: 'storage',
    component: () => import('../views/Storage.vue'),
    meta: {
      title: '缓存管理',
      icon: 'FileTrayFullOutline',
      section: 'system',
      order: 2,
      description: '数据文件与日志',
    },
  },
]

const router = createRouter({
  history: createWebHistory(),
  routes,
})

export default router
