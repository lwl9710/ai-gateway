// 传输层：Tauri IPC 调用与环境检测。纯转发，不做任何 toast / 状态处理。
import { invoke as tauriInvoke } from '@tauri-apps/api/core'

export const isTauri = '__TAURI_INTERNALS__' in window

// 平台标识：macOS 由系统提供 traffic lights，其余平台前端自绘窗口控件
export const isMac = /mac/i.test(
  (navigator as { userAgentData?: { platform?: string } }).userAgentData?.platform ??
    navigator.platform,
)

export function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return tauriInvoke<T>(cmd, args)
}
