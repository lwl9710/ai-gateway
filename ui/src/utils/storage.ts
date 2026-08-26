// localStorage 键统一登记处：新增键必须在此注册，禁止散落硬编码字符串。
// 前缀 ai-gateway: 与历史键保持一致（改名会导致用户已持久化的选择丢失）。
export const LS_KEYS = {
  /** 亮暗主题（composables/useTheme） */
  theme: 'ai-gateway:theme',
  /** 订阅用量卡：当前选中账号（components/dashboard/SubscriptionMiniCard） */
  subAccount: 'ai-gateway:go-account',
  /** 订阅用量卡：当前选中平台 */
  subPlatform: 'ai-gateway:go-platform',
} as const
