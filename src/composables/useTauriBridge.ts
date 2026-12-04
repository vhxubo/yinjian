import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { onMounted, onUnmounted } from 'vue'
import { useNote, type ShortcutSettings } from './useNote'

const EVENT_MODE = 'yinjian://mode-changed'
const EVENT_CLEAR = 'yinjian://clear-requested'
const EVENT_NEW = 'yinjian://new-note-requested'
const EVENT_FOCUS = 'yinjian://focus-requested'
const EVENT_SAFE = 'yinjian://safe-mode'
const EVENT_REVEAL = 'yinjian://reveal-start'
const EVENT_REVEAL_END = 'yinjian://reveal-end'
const EVENT_CLIP_CLEARED = 'yinjian://clipboard-cleared'
const EVENT_CHECK_UPDATE = 'yinjian://check-update'

/** 监听托盘菜单 / 全局快捷键从 Rust 端发来的事件 */
export function useTauriBridge(options?: { onCheckUpdate?: () => void }): void {
  const note = useNote()
  const unlisteners: Array<() => void> = []

  async function init(): Promise<void> {
    note.applyTheme()

    // 先读回上次的笔记，再同步状态给托盘，避免托盘菜单读到旧内容
    await note.hydrateNotes()

    if (!isTauri()) return

    await invoke('sync_state', {
      noteMode: note.mode.value,
      hasText: note.realText.value.length > 0,
    }).catch(() => {})

    unlisteners.push(
      await listen<string>(EVENT_MODE, ({ payload }) => {
        // 托盘三态轮转：plain / blind / mimic（只改当前 tab 的模式，随笔记保存）
        note.setMode(payload === 'mimic' || payload === 'plain' ? payload : 'blind')
      }),
    )
    unlisteners.push(
      await listen(EVENT_CLEAR, () => {
        note.clearText()
      }),
    )
    unlisteners.push(
      await listen(EVENT_NEW, () => {
        note.createNoteTab()
      }),
    )
    unlisteners.push(
      await listen(EVENT_FOCUS, () => {
        note.focusToken.value += 1
      }),
    )
    unlisteners.push(
      await listen(EVENT_SAFE, () => {
        void note.safeMode()
      }),
    )
    unlisteners.push(
      await listen(EVENT_CHECK_UPDATE, () => {
        options?.onCheckUpdate?.()
      }),
    )
    // 按下快捷键 → 显示全部原文；松开 → 立刻隐藏
    let revealAt = 0
    unlisteners.push(
      await listen<{ hold: boolean }>(EVENT_REVEAL, ({ payload }) => {
        revealAt = performance.now()
        note.startReveal(payload?.hold !== false)
      }),
    )
    unlisteners.push(
      await listen(EVENT_REVEAL_END, () => {
        note.endReveal()
      }),
    )
    // 剪贴板定时清除由后端完成，这里只负责给一句可见反馈
    unlisteners.push(
      await listen(EVENT_CLIP_CLEARED, () => {
        note.announce('剪贴板已自动清除')
      }),
    )

    // 兜底：松开事件若被系统/其它程序吞掉，窗口失焦时立即收起覆盖层。
    // 刚显示时的短暂失焦抖动忽略，避免覆盖层刚出现就被自己关掉。
    const onBlur = (): void => {
      if (!note.revealing.value || !note.revealHold.value) return
      if (performance.now() - revealAt < 600) return
      note.endReveal()
      void invoke('end_reveal_command').catch(() => {})
    }
    window.addEventListener('blur', onBlur)
    unlisteners.push(() => window.removeEventListener('blur', onBlur))

    const saved = await invoke<ShortcutSettings>('get_shortcuts').catch(() => null)
    if (saved?.toggle && saved?.safe && saved?.peek) {
      note.shortcuts.value = {
        toggle: saved.toggle,
        safe: saved.safe,
        peek: saved.peek,
      }
    }
  }

  // 关键时机立即落盘：失焦、切到后台、页面卸载（重载/崩溃前）
  function flush(): void {
    void note.saveNow()
  }
  function onVisibilityChange(): void {
    if (document.visibilityState === 'hidden') flush()
  }
  window.addEventListener('blur', flush)
  window.addEventListener('pagehide', flush)
  window.addEventListener('beforeunload', flush)
  document.addEventListener('visibilitychange', onVisibilityChange)

  onMounted(init)
  onUnmounted(() => {
    unlisteners.forEach((fn) => fn())
    window.removeEventListener('blur', flush)
    window.removeEventListener('pagehide', flush)
    window.removeEventListener('beforeunload', flush)
    document.removeEventListener('visibilitychange', onVisibilityChange)
  })
}
