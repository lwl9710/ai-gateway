<script setup lang="ts">
// 供应商健康列表（总览明细双栏②）：启用状态 + 密钥池可用率，点击跳转供应商页。
import { computed } from 'vue'
import { useRouter } from 'vue-router'
import type { Provider } from '../../api'
import { useNow } from '../../composables/useNow'
import { brandColor } from '../../utils/brand'
import KeyPoolBar from '../KeyPoolBar.vue'

const props = defineProps<{ providers: Provider[] }>()

const router = useRouter()
const now = useNow()

interface HealthRow {
  id: string
  name: string
  enabled: boolean
  active: number
  cooldown: number
  disabled: number
  total: number
  /** 可用率 = 可用密钥 / 全部密钥（未启用供应商恒 0，显示「停用」） */
  availPct: number
  cooldownSecs: number
}
const rows = computed<HealthRow[]>(() =>
  props.providers.map((p) => {
    const total = p.active_keys + p.cooldown_keys + p.disabled_keys
    return {
      id: p.id,
      name: p.name,
      enabled: p.enabled,
      active: p.active_keys,
      cooldown: p.cooldown_keys,
      disabled: p.disabled_keys,
      total,
      availPct: p.enabled && total ? Math.round((p.active_keys / total) * 100) : 0,
      cooldownSecs: p.cooldown_until ? Math.max(0, p.cooldown_until - now.value) : 0,
    }
  }),
)
// keypool 健康色与文本
function healthColor(h: HealthRow): string {
  if (!h.total) return 'var(--text-faint)'
  if (!h.enabled || h.active === 0) return 'var(--error)'
  if (h.availPct >= 80) return 'var(--success)'
  return 'var(--warning)'
}
function healthText(h: HealthRow): string {
  if (!h.total) return '无密钥'
  if (!h.enabled) return '已停用'
  if (h.active === 0) return '无可用密钥'
  return `${h.active}/${h.total} 可用`
}
</script>

<template>
  <div>
    <div v-if="!rows.length" class="empty">尚未配置供应商</div>
    <div v-for="h in rows" :key="h.id" class="hrow" :class="{ off: !h.enabled }" @click="router.push('/providers')">
      <span class="hname"><i :style="{ background: brandColor(h.name) }" />{{ h.name }}</span>
      <KeyPoolBar class="hbar" :active="h.active" :cooldown="h.cooldown" :disabled="h.disabled" :height="7" />
      <span class="hmeta mono" :style="{ color: healthColor(h) }">
        {{ healthText(h) }}<template v-if="h.cooldownSecs > 0"> · {{ h.cooldownSecs }}s</template>
      </span>
    </div>
  </div>
</template>

<style scoped>
.empty {
  color: var(--text-faint);
  font-size: 12px;
  padding: 8px 0;
}
.mono {
  font-family: 'JetBrains Mono', Consolas, monospace;
}
.hrow {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7.5px 0;
  border-bottom: 1px solid var(--surface-1);
  font-size: 12.5px;
  cursor: pointer;
}
.hrow:hover {
  background: var(--surface-1);
}
.hrow:last-child {
  border-bottom: none;
}
.hrow.off .hname {
  opacity: 0.55;
}
.hname {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 150px;
  flex: none;
  color: var(--text-strong);
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.hname i {
  width: 8px;
  height: 8px;
  border-radius: 2.5px;
  flex: none;
}
.hbar {
  flex: 1;
  min-width: 0;
}
.hmeta {
  font-size: 11.5px;
  flex: none;
  text-align: right;
}
</style>
