<script setup lang="ts">
import { onMounted, computed } from 'vue'
import { NCard, NGrid, NGridItem, NStatistic, NIcon, NTag, NEmpty } from 'naive-ui'
import { PulseOutline, CashOutline, CheckmarkCircleOutline, CubeOutline } from '@vicons/ionicons5'
import { useUsageStore, useLogsStore } from '../stores'
import { formatNumber, formatUsd, formatPct, formatMs, formatTime } from '../utils/format'
import BarList from '../components/BarList.vue'

const usage = useUsageStore()
const logs = useLogsStore()
onMounted(() => {
  usage.load()
  logs.load()
})

const t = computed(() => usage.totals)
const successRate = computed(() =>
  t.value && t.value.requests ? t.value.success_count / t.value.requests : 0,
)
const recent = computed(() => logs.list.slice(0, 6))
const byModel = computed(() => usage.byModel.map((b) => ({ label: b.label, value: b.requests })))
</script>

<template>
  <div class="page">
    <NGrid cols="1 s:2 l:4" responsive="screen" :x-gap="16" :y-gap="16">
      <NGridItem>
        <NCard>
          <div class="kpi">
            <div class="kpi-icon" style="background: rgba(91,141,239,.14); color:#5b8def"><NIcon :component="PulseOutline" size="22" /></div>
            <NStatistic label="今日请求" :value="t ? t.requests : 0" />
          </div>
        </NCard>
      </NGridItem>
      <NGridItem>
        <NCard>
          <div class="kpi">
            <div class="kpi-icon" style="background: rgba(54,207,201,.14); color:#36cfc9"><NIcon :component="CubeOutline" size="22" /></div>
            <NStatistic label="今日 Token" :value="formatNumber(t ? t.tokens : 0)" />
          </div>
        </NCard>
      </NGridItem>
      <NGridItem>
        <NCard>
          <div class="kpi">
            <div class="kpi-icon" style="background: rgba(255,122,69,.14); color:#ff7a45"><NIcon :component="CashOutline" size="22" /></div>
            <NStatistic label="今日费用" :value="formatUsd(t ? t.cost_usd : 0)" />
          </div>
        </NCard>
      </NGridItem>
      <NGridItem>
        <NCard>
          <div class="kpi">
            <div class="kpi-icon" style="background: rgba(115,209,61,.14); color:#73d13d"><NIcon :component="CheckmarkCircleOutline" size="22" /></div>
            <NStatistic label="成功率" :value="formatPct(successRate)" />
          </div>
        </NCard>
      </NGridItem>
    </NGrid>

    <NGrid cols="1 l:3" responsive="screen" :x-gap="16" :y-gap="16" style="margin-top:16px">
      <NGridItem span="1 l:2">
        <NCard title="各模型用量" :bordered="false"><BarList :items="byModel" /></NCard>
      </NGridItem>
      <NGridItem>
        <NCard title="最近请求" :bordered="false">
          <NEmpty v-if="!recent.length" description="暂无请求" />
          <div v-else class="rec">
            <div v-for="l in recent" :key="l.id" class="rec-row">
              <div class="rec-main">
                <span class="muted">{{ formatTime(l.ts) }}</span>
                <span>{{ l.provider_name }} · <span class="muted">{{ l.model }}</span></span>
              </div>
              <NTag size="tiny" round :bordered="false" :type="l.success ? 'success' : 'error'">
                {{ l.success ? formatMs(l.latency_ms) : l.status }}
              </NTag>
            </div>
          </div>
        </NCard>
      </NGridItem>
    </NGrid>
  </div>
</template>

<style scoped>
.page { width: 100%; }
.kpi { display: flex; align-items: center; gap: 14px; }
.kpi-icon { width: 42px; height: 42px; border-radius: 10px; display: flex; align-items: center; justify-content: center; flex-shrink: 0; }
.rec { display: flex; flex-direction: column; gap: 8px; }
.rec-row { display: flex; align-items: center; justify-content: space-between; font-size: 13px; }
.rec-main { display: flex; flex-direction: column; gap: 2px; }
.muted { opacity: 0.55; }
</style>
