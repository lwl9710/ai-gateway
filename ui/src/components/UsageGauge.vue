<script setup lang="ts">
// 订阅用量展示件（总览 Go 卡与订阅页账号卡共用，合并原先两处复制的实现）：
// 大号百分比 + 窗口 tab（多组时）+ 可选刷新按钮 + 单条进度条 + 底部倒计时 / 更新时间。
// 倒计时基准：reset_in_sec 相对「快照生成时刻」（last_query_at），查询失败保留旧基准。
import { computed, ref } from 'vue'
import { NIcon } from 'naive-ui'
import { RefreshOutline } from '@vicons/ionicons5'
import type { UsageGroup } from '../api'
import { useNow } from '../composables/useNow'
import { hhmm } from '../utils/format'
import { sortedUsageGroups, usageTabLabel, usagePctColor, usageResetText } from '../utils/usage'

const props = withDefaults(
  defineProps<{
    groups?: UsageGroup[] | null
    updatedAt?: number | null
    showRefresh?: boolean
    refreshing?: boolean
  }>(),
  { groups: null, updatedAt: null, showRefresh: false, refreshing: false },
)
defineEmits<{ refresh: [] }>()

const now = useNow()
const tab = ref('') // 选中组名；空或组不存在时回落第一组
const groups = computed(() => sortedUsageGroups(props.groups))
// 选中组：picked 组名命中则用之，否则回落第一组
const current = computed(() => groups.value.find((g) => g.name === tab.value) ?? groups.value[0] ?? null)

// 底部信息行：无重置时间（火山 session 档无活跃窗口，ResetTimestamp=-1）时
// percent=0 → 「当前时段暂无调用」，有量但无窗口 → 「暂无重置时间」；其余倒计时。
// 文案规则收拢在 utils/usage.ts 的 usageResetText（与订阅页窗口行共用）
function remaining(): string {
  const g = current.value
  if (!g) return '尚未查询'
  return usageResetText(g, props.updatedAt, now.value)
}
</script>

<template>
  <div class="ug">
    <div class="gomid">
      <span v-if="current" class="v mono" :style="{ color: usagePctColor(current.percent) }">{{ current.percent }}%</span>
      <span v-else class="v mono">—</span>
      <span v-if="groups.length > 1" class="wtabs">
        <span
          v-for="g in groups"
          :key="g.name"
          :class="{ on: current?.name === g.name }"
          @click="tab = g.name"
        >{{ usageTabLabel(g) }}</span>
      </span>
      <button
        v-if="showRefresh"
        class="refbtn"
        :class="{ spin: refreshing }"
        title="刷新用量"
        :disabled="refreshing"
        @click="$emit('refresh')"
      >
        <NIcon :component="RefreshOutline" :size="13" />
      </button>
    </div>
    <div class="gbar">
      <i v-if="current" :style="{ width: current.percent + '%', background: usagePctColor(current.percent) }" />
    </div>
    <div class="gfoot">
      <span>{{ remaining() }}</span>
      <span v-if="updatedAt" class="mono">{{ hhmm(updatedAt) }} 更新</span>
    </div>
  </div>
</template>

<style scoped>
.ug {
  display: flex;
  flex-direction: column;
}
.gomid {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 2px 0;
}
.gomid .v {
  font-size: 26px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.01em;
}
.wtabs {
  display: inline-flex;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-control);
  overflow: hidden;
  margin-left: auto;
}
.wtabs span {
  text-align: center;
  font-size: 11px;
  padding: 3.5px 8px;
  color: var(--text-faint);
  cursor: pointer;
}
.wtabs span.on {
  background: var(--accent-tint);
  color: var(--accent);
  font-weight: 600;
}
.refbtn {
  width: 26px;
  height: 26px;
  border-radius: var(--radius-control);
  border: 1px solid var(--border-hairline);
  background: transparent;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  flex: none;
}
.refbtn:hover:not(:disabled) {
  color: var(--accent);
  border-color: var(--accent);
}
.refbtn:disabled {
  opacity: 0.5;
  cursor: default;
}
/* 刷新中：图标旋转（disabled 半透明保留，动效指示进行中）；keyframes 在 global.css */
.refbtn.spin {
  opacity: 1;
}
.refbtn.spin :deep(svg) {
  animation: refspin 0.9s linear infinite;
}
.gbar {
  height: 10px;
  background: var(--surface-2);
  border-radius: var(--radius-pill);
  overflow: hidden;
  margin: 10px 0 8px;
}
.gbar i {
  display: block;
  height: 100%;
  border-radius: var(--radius-pill);
  transition: width 0.4s ease;
}
.gfoot {
  display: flex;
  justify-content: space-between;
  font-size: 11.5px;
  color: var(--text-faint);
}
.mono {
  font-family: 'JetBrains Mono', Consolas, monospace;
}

/* 窄窗降级（原总览 Go 卡的响应式规则随组件收拢至此）：百分比行与底部信息行允许折行 */
@media (max-width: 700px) {
  .gomid {
    flex-wrap: wrap;
    row-gap: 8px;
  }
  .gomid .wtabs {
    margin-left: auto;
  }
  .gfoot {
    flex-wrap: wrap;
    gap: 4px 10px;
  }
}
</style>
