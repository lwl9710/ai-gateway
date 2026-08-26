<script setup lang="ts">
// 最近请求列表（总览明细双栏②）：时间 / 供应商 / 模型·客户端 / Token / 状态 / 延时。
import type { GatewayKey, LogEntry } from '../../api'
import { formatNumber, formatMs, hhmm, tokOf } from '../../utils/format'
import { brandColor } from '../../utils/brand'

defineProps<{ logs: LogEntry[]; clients: GatewayKey[] }>()

function clientName(gatewayKeyId: string | null, clients: GatewayKey[]): string {
  return clients.find((k) => k.id === gatewayKeyId)?.name ?? '—'
}
</script>

<template>
  <div>
    <div v-if="!logs.length" class="empty">暂无请求</div>
    <div v-for="l in logs" :key="l.id" class="row4">
      <span class="t mono">{{ hhmm(l.ts) }}</span>
      <span class="pv"><i :style="{ background: brandColor(l.provider_name) }" /><b>{{ l.provider_name || '-' }}</b></span>
      <span class="m">{{ l.model || '-' }} · {{ clientName(l.gateway_key_id, clients) }}</span>
      <span class="tok mono">{{ l.success ? formatNumber(tokOf(l)) : '—' }}</span>
      <span class="st mono" :class="l.success ? 'ok' : 'bad'">{{ l.success ? l.status || 200 : l.status || 'ERR' }}</span>
      <span class="lat mono">{{ l.success ? formatMs(l.latency_ms) : '—' }}</span>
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
.row4 {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 7.5px 0;
  border-bottom: 1px solid var(--surface-1);
  font-size: 12.5px;
}
.row4:hover {
  background: var(--surface-1);
}
.row4:last-child {
  border-bottom: none;
}
.row4 .t {
  font-size: 11.5px;
  color: var(--text-faint);
  width: 46px;
  flex: none;
}
.row4 .pv {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 118px;
  flex: none;
}
.row4 .pv i {
  width: 8px;
  height: 8px;
  border-radius: 2.5px;
  flex: none;
}
.row4 .pv b {
  color: var(--text-strong);
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.row4 .m {
  color: var(--text-muted);
  flex: 1;
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.row4 .tok {
  font-size: 11.5px;
  color: var(--text-faint);
  width: 44px;
  text-align: right;
  flex: none;
}
.row4 .st {
  font-size: 11px;
  font-weight: 600;
  flex: none;
}
.row4 .st.ok {
  color: var(--success);
}
.row4 .st.bad {
  color: var(--error);
}
.row4 .lat {
  font-size: 11.5px;
  color: var(--text-faint);
  width: 52px;
  text-align: right;
  flex: none;
}
@media (max-width: 700px) {
  .row4 .tok {
    display: none;
  }
}
@media (max-width: 520px) {
  .row4 .pv {
    width: 96px;
  }
  .row4 .t {
    width: 40px;
  }
}
</style>
