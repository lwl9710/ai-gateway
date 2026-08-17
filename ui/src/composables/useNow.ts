import type { Ref } from 'vue'
import { onScopeDispose, ref } from 'vue'
import { secsUntil } from '../utils/format'

// 全局共享的 1s tick（Unix 秒）：所有需要秒级自刷新的展示（密钥冷却倒计时、
// 用量重置倒计时等）订阅同一个 now，避免每个视图各开一个 setInterval。
// 首个订阅者启动 interval，最后一个作用域销毁时停掉。
const now = ref(Math.floor(Date.now() / 1000))
let timer: ReturnType<typeof setInterval> | null = null
let subscribers = 0

export function useNow(): Readonly<Ref<number>> {
  subscribers++
  if (!timer) {
    timer = setInterval(() => {
      now.value = Math.floor(Date.now() / 1000)
    }, 1000)
  }
  onScopeDispose(() => {
    subscribers--
    if (subscribers <= 0 && timer) {
      clearInterval(timer)
      timer = null
      subscribers = 0
    }
  })
  return now
}

// 倒计时函数：入参为 Unix 秒时间点，返回剩余秒数（空值 / 已过期为 0）。
// 函数体内读取 useNow() 的响应式 now，在模板 / computed 中调用即可随秒级 tick 重算。
export function useCountdown(): (unixSec: number | null | undefined) => number {
  const now = useNow()
  return (unixSec) => secsUntil(unixSec, now.value)
}
