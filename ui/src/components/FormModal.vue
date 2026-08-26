<script setup lang="ts">
import { NModal, NForm, NButton, NSpace } from 'naive-ui'

withDefaults(
  defineProps<{
    show: boolean
    title: string
    width?: string
    saving?: boolean
    saveText?: string
  }>(),
  { width: '520px', saving: false, saveText: '保存' },
)

const emit = defineEmits<{ 'update:show': [v: boolean]; save: [] }>()
</script>

<template>
  <NModal
    :show="show"
    preset="card"
    :style="{ width, maxWidth: 'calc(100vw - 32px)' }"
    :content-style="{ maxHeight: 'calc(90vh - 130px)', overflowY: 'auto' }"
    :title="title"
    @update:show="(v: boolean) => emit('update:show', v)"
  >
    <NForm label-placement="top" :show-feedback="false" class="form-modal">
      <slot />
    </NForm>
    <template #footer>
      <NSpace justify="end">
        <NButton @click="emit('update:show', false)">取消</NButton>
        <NButton type="primary" :loading="saving" @click="emit('save')">{{ saveText }}</NButton>
      </NSpace>
    </template>
  </NModal>
</template>

<style scoped>
/* 表单项统一 12px 间距（对齐原有手写弹窗的节奏），免去逐项内联 margin */
.form-modal :deep(.n-form-item + .n-form-item) {
  margin-top: 12px;
}
</style>
