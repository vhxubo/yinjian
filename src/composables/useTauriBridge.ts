import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { onMounted, onUnmounted } from 'vue'
import { useNote, type ShortcutSettings } from './useNote'

const EVENT_MODE = 'blanknote://mode-changed'
const EVENT_CLEAR = 'blanknote://clear-requested'
const EVENT_FOCUS = 'blanknote://focus-requested'
const EVENT_SAFE = 'blanknote://safe-mode'
const EVENT_REVEAL = 'blanknote://reveal-start'
const EVENT_REVEAL_END = 'blanknote://reveal-end'

/** 监听托盘菜单 / 全局快捷键从 Rust 端发来的事件 */
export function useTauriBridge(): void {
  const note = useNote()
  const unlisteners: Array<() => void> = []

  async function init(): Promise<void> {
    note.applyTheme()
    if (!isTauri()) return

    await invoke('sync_state', {
      noteMode: note.mode.value,
      hasText: note.realText.value.length > 0,
    }).catch(() => {})

    unlisteners.push(
      await listen<string>(EVENT_MODE, ({ payload }) => {
        note.setMode(payload === 'mimic' ? 'mimic' : 'blind', false)
      }),
    )
    unlisteners.push(
      await listen(EVENT_CLEAR, () => {
        note.clearText()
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

  onMounted(init)
  onUnmounted(() => unlisteners.forEach((fn) => fn()))
}
