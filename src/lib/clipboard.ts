import { invoke, isTauri } from '@tauri-apps/api/core'
import { writeText } from '@tauri-apps/plugin-clipboard-manager'
import { useNote } from '../composables/useNote'

/**
 * 把原文写入系统剪贴板：
 * 1. copy 事件中同步写 clipboardData，保证事件结束时剪贴板已有内容；
 * 2. Tauri 下调用后端 write_secret（不进入剪贴板历史）；
 * 3. 后端失败时退回剪贴板插件；浏览器中退回 navigator.clipboard。
 *
 * 只要走后端，就会按隐私设置挂一个「延时自动清除」：到点后只在剪贴板仍是
 * 这段原文时才清空，用户中途复制了别的内容不会被误删。清除逻辑放在 Rust 里，
 * 窗口隐藏 / 页面挂起时也照常生效。
 */
export async function copyRealText(text: string, clipboardData?: DataTransfer | null): Promise<boolean> {
  try {
    clipboardData?.setData('text/plain', text)
  } catch {
    /* clipboardData 可能只读 */
  }

  if (isTauri()) {
    const clearAfterSeconds = useNote().clipboardClearDelay.value
    try {
      await invoke('copy_to_clipboard', { text, clearAfterSeconds })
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
