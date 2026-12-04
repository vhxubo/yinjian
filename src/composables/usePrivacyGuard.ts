import { onMounted, onUnmounted, watch } from 'vue'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { useNote } from './useNote'

/** 空闲检查间隔：阈值判断精度，5s 足够且开销可忽略 */
const IDLE_TICK_MS = 5000
/** 失焦后等一拍再确认：隐藏/最小化到托盘也会触发 blur，那不是泄露面 */
const BLUR_CONFIRM_MS = 150
/** 任何一项都算「人还在」；pointermove 也在内，鼠标划过窗口就不算闲置 */
const ACTIVITY_EVENTS = [
  'pointerdown',
  'pointermove',
  'keydown',
  'wheel',
  'input',
  'touchstart',
  'focus',
] as const

/**
 * 两道「忘记切模式」的兜底：
 * 1. 无操作 N 分钟 → 自动切盲打（人离开了，但窗口还停在普通模式）；
 * 2. 窗口失焦 → 立刻切盲打（切到别的应用，原文还亮着）。
 *
 * 都只在 plain 下触发：盲打/伪装本来就不显示原文，再切一次只会打断用户。
 * 真正的落点仍是 `setMode`，所以托盘、持久化、后端镜像状态都与手动切换一致。
 */
export function usePrivacyGuard(): void {
  const { mode, privacy, setMode, revealing, announce } = useNote()

  let lastActivity = Date.now()
  let timer: ReturnType<typeof setInterval> | undefined

  function markActivity(): void {
    lastActivity = Date.now()
  }

  /** 只有普通模式需要收拢；返回是否真的切了 */
  function switchToBlind(reason: string): boolean {
    if (mode.value !== 'plain') return false
    setMode('blind')
    announce(reason)
    lastActivity = Date.now()
    return true
  }

  function checkIdle(): void {
    if (!privacy.value.idleEnabled) return
    if (mode.value !== 'plain') return
    // 正在按住查看原文时别抢：覆盖层会被强行撤掉
    if (revealing.value) return
    // 窗口已经不可见，切不切都看不见，等回到前台再说
    if (document.visibilityState === 'hidden') return

    const idleMs = privacy.value.idleMinutes * 60_000
    if (Date.now() - lastActivity < idleMs) return
    switchToBlind(`已闲置 ${privacy.value.idleMinutes} 分钟，自动切到盲打`)
  }

  function onBlur(): void {
    if (!privacy.value.blurToBlind) return
    window.setTimeout(() => {
      void confirmBlur()
    }, BLUR_CONFIRM_MS)
  }

  /**
   * blur 之后窗口可能只是被隐藏/最小化到托盘 —— 那种情况下屏幕上没有原文，
   * 没必要改模式（否则用户下次打开会发现模式莫名其妙变了）。
   */
  async function confirmBlur(): Promise<void> {
    if (mode.value !== 'plain') return
    if (document.visibilityState === 'hidden') return
    if (isTauri()) {
      try {
        const current = getCurrentWindow()
        const [visible, minimized] = await Promise.all([current.isVisible(), current.isMinimized()])
        if (!visible || minimized) return
      } catch {
        // 读不到窗口状态就按“仍然可见”处理：宁可多切一次，也不漏掉暴露
      }
    }
    switchToBlind('窗口失焦，已切到盲打')
  }

  function onVisibilityChange(): void {
    // 回到前台重新起算：窗口被切走/隐藏的这段时间不该算进闲置
    if (document.visibilityState === 'visible') markActivity()
  }

  // 用户主动切到普通模式时重新起算，保证每次都有完整的一个周期
  watch(mode, markActivity)

  onMounted(() => {
    markActivity()
    for (const event of ACTIVITY_EVENTS) {
      window.addEventListener(event, markActivity, { passive: true })
    }
    window.addEventListener('blur', onBlur)
    document.addEventListener('visibilitychange', onVisibilityChange)
    timer = setInterval(checkIdle, IDLE_TICK_MS)
  })

  onUnmounted(() => {
    for (const event of ACTIVITY_EVENTS) {
      window.removeEventListener(event, markActivity)
    }
    window.removeEventListener('blur', onBlur)
    document.removeEventListener('visibilitychange', onVisibilityChange)
    clearInterval(timer)
    timer = undefined
  })
}
