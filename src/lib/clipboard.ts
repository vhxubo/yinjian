import { invoke, isTauri } from '@tauri-apps/api/core'
import { writeText } from '@tauri-apps/plugin-clipboard-manager'

/**
 * 把原文写入系统剪贴板：
 * 1. copy 事件中同步写 clipboardData，保证事件结束时剪贴板已有内容；
 * 2. Tauri 下调用后端 write_secret（不进入剪贴板历史）；
 * 3. 后端失败时退回剪贴板插件；浏览器中退回 navigator.clipboard。
 */
export async function copyRealText(text: string, clipboardData?: DataTransfer | null): Promise<boolean> {
  try {
    clipboardData?.setData('text/plain', text)
  } catch {
    /* clipboardData 可能只读 */
  }

  if (isTauri()) {
    try {
      await invoke('copy_to_clipboard', { text })
      return true
    } catch {
      try {
        await writeText(text)
        return true
      } catch {
        /* 继续走浏览器兜底 */
      }
    }
  }

  try {
    await navigator.clipboard.writeText(text)
    return true
  } catch {
    /* 继续尝试 execCommand */
  }

  try {
    const helper = document.createElement('textarea')
    helper.value = text
    helper.style.position = 'fixed'
    helper.style.opacity = '0'
    document.body.appendChild(helper)
    helper.select()
    const ok = document.execCommand('copy')
    helper.remove()
    return ok
  } catch {
    return false
  }
}

/** 有选区时复制选区对应的原文；无选区时复制整段原文 */
export function sliceBySelection(element: HTMLTextAreaElement, realText: string): string {
  const { selectionStart: start, selectionEnd: end } = element
  return end > start ? realText.slice(start, end) : realText
}
