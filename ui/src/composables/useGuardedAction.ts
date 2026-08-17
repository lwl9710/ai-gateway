import type { Ref } from 'vue'
import { useMessage } from 'naive-ui'

export interface GuardOptions<A extends unknown[], R> {
  /** 包裹期间置 true 的 loading ref（如按钮 :loading） */
  busy?: Ref<boolean>
  /** 成功提示文案；函数形态可消费返回值；省略则不提示 */
  success?: string | ((result: R, ...args: A) => string)
  /** 失败提示前缀，默认「操作失败」 */
  error?: string
  /** 成功后的回调（如重载列表），提示之后执行 */
  after?: (...args: A) => unknown
}

// 统一的按钮动作包装：防重入 + loading + try/catch + toast + 完成后回调。
// 替代散落各视图的 try { ... message.success } catch { message.error } 样板。
// 参数原样透传，便于模板里直接绑定行内动作（如 remove(row.id)）。
export function useGuardedAction() {
  const message = useMessage()

  function guard<A extends unknown[], R>(
    fn: (...args: A) => Promise<R>,
    opts: GuardOptions<A, R> = {},
  ): (...args: A) => Promise<R | undefined> {
    return async (...args: A) => {
      if (opts.busy?.value) return
      opts.busy && (opts.busy.value = true)
      try {
        const result = await fn(...args)
        const text = typeof opts.success === 'function' ? opts.success(result, ...args) : opts.success
        if (text) message.success(text)
        await opts.after?.(...args)
        return result
      } catch (e) {
        message.error((opts.error ?? '操作失败') + '：' + String(e))
        return undefined
      } finally {
        opts.busy && (opts.busy.value = false)
      }
    }
  }

  return { guard }
}
