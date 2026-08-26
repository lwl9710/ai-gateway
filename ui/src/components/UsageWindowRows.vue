<script setup lang="ts">
// 订阅页账号卡的用量窗口行：每组一行平铺（窗口标签 + 进度条 + 百分比 + 重置倒计时），
// 与总览 UsageGauge（tab 切换单组）互补 —— 卡片空间充裕时三窗口一眼全览。
// 倒计时基准同 UsageGauge：reset_in_sec 相对「快照生成时刻」，文案规则收拢在 utils/usage.ts。
import { computed } from 'vue'
import type { UsageGroup } from '../api'
import { useNow } from '../composables/useNow'
import { sortedUsageGroups, usagePctColor, usageResetText, usageRowLabel } from '../utils/usage'

const props = withDefaults(
  defineProps<{
    groups?: UsageGroup[] | null
    updatedAt?: number | null
    /** 展示旧快照（查询失败降级）时整块降透明 */
    dimmed?: boolean
  }>(),
  { groups: null, updatedAt: null, dimmed: false },
)

const now = useNow()
const groups = computed(() => sortedUsageGroups(props.groups))

// 快照存在但缺「本月」组（Kimi 无月档、opencode 部分套餐不下发）时补占位行：
// 明确呈现「平台未提供」而非看起来像漏渲染；与正常行同构，斜纹空条 + — 区别于 0%。
interface WinRow {
  g?: UsageGroup
  na?: boolean
}
const rows = computed<WinRow[]>(() => {
  const gs = groups.value
  if (!gs.length) return []
  const out: WinRow[] = gs.map((g) => ({ g }))
  if (!gs.some((g) => g.name === 'monthly')) out.push({ na: true })
  return out
})
</script>

<template>
  <div class="winrows" :class="{ dimmed }">
    <div v-for="r in rows" :key="r.g?.name ?? 'na-monthly'" class="winrow" :class="{ na: r.na }">
      <template v-if="r.g">
        <span class="wl">{{ usageRowLabel(r.g) }}</span>
        <div class="wbar">
          <i :style="{ width: r.g.percent + '%', background: usagePctColor(r.g.percent) }" />
        </div>
        <span class="wp mono" :style="{ color: usagePctColor(r.g.percent) }">{{ r.g.percent }}%</span>
        <span class="wr">{{ usageResetText(r.g, updatedAt, now) }}</span>
      </template>
      <template v-else>
        <span class="wl">本月</span>
        <div class="wbar"><i /></div>
        <span class="wp mono">—</span>
        <span class="wr">平台未提供本月数据</span>
      </template>
    </div>
  </div>
</template>

<style scoped>
.winrows {
  border-top: 1px solid var(--border-hairline);
}
.winrow {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 9px 0;
  border-bottom: 1px dashed var(--border-hairline);
  font-size: 12px;
}
.winrow:last-child {
  border-bottom: none;
  padding-bottom: 2px;
}
.wl {
  width: 34px;
  flex: none;
  color: var(--text-muted);
}
.wbar {
  flex: 1;
  height: 8px;
  min-width: 0;
  border-radius: var(--radius-pill);
  background: var(--surface-2);
  overflow: hidden;
}
.wbar i {
  display: block;
  height: 100%;
  border-radius: var(--radius-pill);
  transition: width 0.4s ease;
}
.wp {
  width: 42px;
  flex: none;
  text-align: right;
  font-weight: 600;
}
.wr {
  width: 132px;
  flex: none;
  text-align: right;
  color: var(--text-faint);
  font-size: 11px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
/* 查询失败后的旧快照降透明呈现 */
.dimmed .wbar i,
.dimmed .wp {
  opacity: 0.55;
}
/* 「本月」缺项占位行：整体降透明，斜纹空条区别于 0%（0% 是有数据、这是没下发） */
.winrow.na {
  opacity: 0.6;
}
.winrow.na .wbar i {
  width: 100%;
  background: repeating-linear-gradient(-45deg, transparent 0 4px, var(--border-strong) 4px 6px);
}

@media (max-width: 560px) {
  .wr {
    width: auto;
    max-width: 132px;
  }
}
</style>
