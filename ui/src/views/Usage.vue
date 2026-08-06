<script setup lang="ts">
import { onMounted, ref, computed } from 'vue'
import { NCard, NGrid, NGridItem, NStatistic, NSpace, NRadioGroup, NRadioButton } from 'naive-ui'
import { useUsageStore } from '../stores'
import { formatNumber, formatUsd } from '../utils/format'
import AreaChart from '../components/AreaChart.vue'
import BarList from '../components/BarList.vue'

const usage = useUsageStore()
onMounted(() => usage.load())

const metric = ref<'requests' | 'tokens' | 'cost_usd'>('requests')
const metricFormat = { requests: formatNumber, tokens: formatNumber, cost_usd: formatUsd }
const trendData = computed(() => usage.daily.map((d) => ({ label: d.day, value: d[metric.value] })))
const byModelItems = computed(() => usage.byModel.map((b) => ({ label: b.label, value: b.requests })))
const byProviderItems = computed(() => usage.byProvider.map((b) => ({ label: b.label, value: b.requests })))
</script>

<template>
  <div class="page">
    <NGrid cols="2 l:4" responsive="screen" :x-gap="16" :y-gap="16">
      <NGridItem><NCard :bordered="false"><NStatistic label="近 7 天请求" :value="formatNumber(usage.totals?.requests || 0)" /></NCard></NGridItem>
      <NGridItem><NCard :bordered="false"><NStatistic label="近 7 天 Token" :value="formatNumber(usage.totals?.tokens || 0)" /></NCard></NGridItem>
      <NGridItem><NCard :bordered="false"><NStatistic label="近 7 天费用" :value="formatUsd(usage.totals?.cost_usd || 0)" /></NCard></NGridItem>
      <NGridItem><NCard :bordered="false"><NStatistic label="成功数" :value="usage.totals?.success_count || 0" /></NCard></NGridItem>
    </NGrid>

    <NCard :bordered="false" style="margin-top:16px">
      <template #header>
        <NSpace align="center" justify="space-between" style="width:100%">
          <span>用量趋势（近 7 天）</span>
          <NRadioGroup v-model:value="metric" size="small">
            <NRadioButton value="requests">请求数</NRadioButton>
            <NRadioButton value="tokens">Token</NRadioButton>
            <NRadioButton value="cost_usd">费用</NRadioButton>
          </NRadioGroup>
        </NSpace>
      </template>
      <AreaChart :data="trendData" :height="240" :format="metricFormat[metric]" />
    </NCard>

    <NGrid cols="1 l:2" responsive="screen" :x-gap="16" :y-gap="16" style="margin-top:16px">
      <NGridItem><NCard title="按模型" :bordered="false"><BarList :items="byModelItems" /></NCard></NGridItem>
      <NGridItem><NCard title="按供应商" :bordered="false"><BarList :items="byProviderItems" /></NCard></NGridItem>
    </NGrid>
  </div>
</template>

<style scoped>
.page { width: 100%; }
</style>
