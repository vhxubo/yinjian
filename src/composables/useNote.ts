import { computed, ref, watch } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { buildMimicText, countChars, DEFAULT_MIMIC_TEMPLATE } from '../lib/mimic'

export type Mode = 'blind' | 'mimic'

export interface ShortcutSettings {
  toggle: string
  safe: string
  /** 按住查看原文：按下显示全部原文，松开立即隐藏 */
  peek: string
}

const DEFAULT_SHORTCUTS: ShortcutSettings = {
  toggle: 'Alt+Shift+B',
  safe: 'Ctrl+Shift+H',
  peek: 'Alt+Shift+P',
}

const KEY = {
  mode: 'blanknote:mode',
  text: 'blanknote:text',
  template: 'blanknote:template',
  offset: 'blanknote:offset',
  theme: 'blanknote:theme',
  shortcuts: 'blanknote:shortcuts',
} as const

function read<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key)
    return raw === null ? fallback : (JSON.parse(raw) as T)
  } catch {
    return fallback
  }
}

function write(key: string, value: unknown): void {
  try {
    localStorage.setItem(key, JSON.stringify(value))
  } catch {
    /* 存储不可用时静默降级 */
  }
}

// 单例状态：所有组件共享同一份真实文本
const mode = ref<Mode>(read<Mode>(KEY.mode, 'blind') === 'mimic' ? 'mimic' : 'blind')
const realText = ref<string>(read<string>(KEY.text, ''))
const mimicTemplate = ref<string>(read<string>(KEY.template, DEFAULT_MIMIC_TEMPLATE))
const templateOffset = ref<number>(read<number>(KEY.offset, 0))
const theme = ref<'light' | 'dark'>(
  read<'light' | 'dark'>(KEY.theme, 'light') === 'dark' ? 'dark' : 'light',
)
const shortcuts = ref<ShortcutSettings>({
  ...DEFAULT_SHORTCUTS,
  ...read<Partial<ShortcutSettings>>(KEY.shortcuts, {}),
})
const focusToken = ref(0)
/** 是否正在展示原文覆盖层（按住快捷键期间 / 托盘定时查看期间） */
const revealing = ref(false)
/** true = 按住查看（松开即隐藏）；false = 定时查看（托盘菜单） */
const revealHold = ref(true)

/** 后端已把窗口亮出来，这里只负责点亮覆盖层 */
function startReveal(hold = true): void {
  revealHold.value = hold
  revealing.value = true
}

/** 松开快捷键 / 到时 / 主动收起：立刻撤掉覆盖层，不加过渡避免残留 */
function endReveal(): void {
  if (!revealing.value) return
  revealing.value = false
  revealHold.value = true
}

/** 屏幕上看到的伪装文本，长度与真实文本严格一致 */
const displayText = computed(() =>
  buildMimicText(realText.value, mimicTemplate.value, templateOffset.value),
)
const charCount = computed(() => countChars(realText.value))

watch(mode, (value) => write(KEY.mode, value))
watch(realText, (value) => write(KEY.text, value))
watch(mimicTemplate, (value) => write(KEY.template, value))
watch(templateOffset, (value) => write(KEY.offset, value))
watch(theme, (value) => {
  write(KEY.theme, value)
  document.documentElement.classList.toggle('dark', value === 'dark')
})
watch(shortcuts, (value) => write(KEY.shortcuts, value), { deep: true })

// 同步状态给 Rust，托盘菜单据此切换模式
let syncTimer: ReturnType<typeof setTimeout> | undefined
watch([mode, realText], () => {
  if (!isTauri()) return
  clearTimeout(syncTimer)
  syncTimer = setTimeout(() => {
    void invoke('sync_state', { noteMode: mode.value, hasText: realText.value.length > 0 }).catch(
      () => {},
    )
  }, 120)
})

function applyTheme(): void {
  document.documentElement.classList.toggle('dark', theme.value === 'dark')
}

function setMode(next: Mode, syncBackend = true): void {
  if (mode.value === next) return
  mode.value = next
  focusToken.value += 1
  if (syncBackend && isTauri()) {
    void invoke('set_mode', { noteMode: next }).catch(() => {})
  }
}

function toggleMode(): void {
  setMode(mode.value === 'blind' ? 'mimic' : 'blind')
}

function clearText(): void {
  if (realText.value.length === 0) return
  realText.value = ''
  focusToken.value += 1
}

function toggleTheme(): void {
  theme.value = theme.value === 'dark' ? 'light' : 'dark'
}

/** 快捷键由 Rust 持有并注册；这里只负责把新配置交给后端 */
async function setShortcuts(next: ShortcutSettings): Promise<string | null> {
  try {
    await invoke('update_shortcuts', {
      toggle: next.toggle,
      safe: next.safe,
      peek: next.peek,
    })
    shortcuts.value = { ...next }
    return null
  } catch (error) {
    return String(error)
  }
}

/** 安全模式：切回盲打、清空剪贴板、隐藏窗口 */
async function safeMode(): Promise<void> {
  mode.value = 'blind'
  focusToken.value += 1
  if (!isTauri()) return
  await invoke('clear_clipboard').catch(() => {})
  await invoke('hide_window').catch(() => {})
}

export function useNote() {
  return {
    mode,
    realText,
    displayText,
    charCount,
    mimicTemplate,
    templateOffset,
    theme,
    shortcuts,
    focusToken,
    revealing,
    revealHold,
    applyTheme,
    setMode,
    toggleMode,
    clearText,
    toggleTheme,
    setShortcuts,
    safeMode,
    startReveal,
    endReveal,
    resetTemplate: () => {
      mimicTemplate.value = DEFAULT_MIMIC_TEMPLATE
      templateOffset.value = 0
    },
  }
}
