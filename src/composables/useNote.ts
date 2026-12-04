import { computed, ref, watch } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { buildMimicText, countChars, DEFAULT_MIMIC_TEMPLATE } from '../lib/mimic'

/** plain = 普通（文字可见）；blind = 盲打（全透明）；mimic = 伪装（等长替代文案） */
export type Mode = 'plain' | 'blind' | 'mimic'

export interface ShortcutSettings {
  toggle: string
  safe: string
  /** 按住查看原文：按下显示全部原文，松开立即隐藏 */
  peek: string
}

/**
 * 自动化隐私策略。三项都只在「普通」模式下生效：
 * 盲打/伪装本身不显示原文，没有继续收拢的必要。
 */
export interface PrivacySettings {
  /** 无操作 N 分钟后自动切到盲打 */
  idleEnabled: boolean
  idleMinutes: number
  /** 窗口失焦立刻切到盲打 */
  blurToBlind: boolean
  /** 复制原文后延时清除剪贴板 */
  clipboardClearEnabled: boolean
  clipboardClearSeconds: number
}

/** 后端 note.json 的结构 */
export interface NoteSnapshot {
  version: number
  text: string
  updatedAt: number
}

const DEFAULT_SHORTCUTS: ShortcutSettings = {
  toggle: 'Alt+Shift+B',
  safe: 'Ctrl+Shift+H',
  peek: 'Alt+Shift+P',
}

const DEFAULT_PRIVACY: PrivacySettings = {
  idleEnabled: true,
  idleMinutes: 5,
  blurToBlind: true,
  clipboardClearEnabled: true,
  clipboardClearSeconds: 30,
}

const KEY = {
  mode: 'blanknote:mode',
  text: 'blanknote:text',
  template: 'blanknote:template',
  offset: 'blanknote:offset',
  theme: 'blanknote:theme',
  shortcuts: 'blanknote:shortcuts',
  privacy: 'blanknote:privacy',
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

function normalizeMode(raw: unknown): Mode {
  return raw === 'blind' || raw === 'mimic' ? raw : 'plain'
}

/** 数字配置容错：NaN / 越界 / 小数都收敛回合法区间，避免 localStorage 里手改出坏值 */
export function clampNumber(value: unknown, min: number, max: number, fallback: number): number {
  const numeric = typeof value === 'number' ? value : Number(value)
  if (!Number.isFinite(numeric)) return fallback
  return Math.min(max, Math.max(min, Math.round(numeric)))
}

function normalizePrivacy(raw: Partial<PrivacySettings> | null | undefined): PrivacySettings {
  const value = { ...DEFAULT_PRIVACY, ...(raw ?? {}) }
  return {
    idleEnabled: value.idleEnabled !== false,
    idleMinutes: clampNumber(value.idleMinutes, 1, 120, DEFAULT_PRIVACY.idleMinutes),
    blurToBlind: value.blurToBlind !== false,
    clipboardClearEnabled: value.clipboardClearEnabled !== false,
    clipboardClearSeconds: clampNumber(
      value.clipboardClearSeconds,
      5,
      600,
      DEFAULT_PRIVACY.clipboardClearSeconds,
    ),
  }
}

// 单例状态：所有组件共享同一份真实文本
const mode = ref<Mode>(normalizeMode(read<unknown>(KEY.mode, 'plain')))
const realText = ref<string>(read<string>(KEY.text, ''))
/** 启动瞬间的内容，用来判断「恢复完成前用户是否已经开始输入」 */
const bootText = realText.value
const mimicTemplate = ref<string>(read<string>(KEY.template, DEFAULT_MIMIC_TEMPLATE))
const templateOffset = ref<number>(read<number>(KEY.offset, 0))
const theme = ref<'light' | 'dark'>(
  read<'light' | 'dark'>(KEY.theme, 'light') === 'dark' ? 'dark' : 'light',
)
const shortcuts = ref<ShortcutSettings>({
  ...DEFAULT_SHORTCUTS,
  ...read<Partial<ShortcutSettings>>(KEY.shortcuts, {}),
})
const privacy = ref<PrivacySettings>(
  normalizePrivacy(read<Partial<PrivacySettings> | null>(KEY.privacy, null)),
)
/** 环境提示（自动隐蔽、剪贴板自清等），由 App.vue 转成底部 toast */
const notice = ref('')
const focusToken = ref(0)
/** 是否正在展示原文覆盖层（按住快捷键期间 / 托盘定时查看期间） */
const revealing = ref(false)
/** true = 按住查看（松开即隐藏）；false = 定时查看（托盘菜单） */
const revealHold = ref(true)
/** 笔记文件路径（设置面板展示用） */
const notePath = ref('')
/** 是否已完成磁盘恢复，避免恢复结果覆盖用户刚输入的内容 */
const restored = ref(false)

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

let draftTimer: ReturnType<typeof setTimeout> | undefined

/**
 * 每次输入：localStorage 同步镜像（浏览器预览/兜底），
 * Tauri 下再把草稿推给后端内存，真正的磁盘写入由后端定时完成。
 */
watch(realText, (value) => {
  write(KEY.text, value)
  if (!isTauri()) return
  clearTimeout(draftTimer)
  draftTimer = setTimeout(() => {
    void invoke('note_draft', { text: value }).catch(() => {})
  }, 120)
})

watch(mode, (value) => write(KEY.mode, value))
watch(mimicTemplate, (value) => write(KEY.template, value))
watch(templateOffset, (value) => write(KEY.offset, value))
watch(theme, (value) => {
  write(KEY.theme, value)
  document.documentElement.classList.toggle('dark', value === 'dark')
})
watch(shortcuts, (value) => write(KEY.shortcuts, value), { deep: true })
watch(privacy, (value) => write(KEY.privacy, value), { deep: true })

/** 复制原文后延迟多久清剪贴板；0 = 关闭（后端据此跳过定时线程） */
const clipboardClearDelay = computed(() =>
  privacy.value.clipboardClearEnabled ? privacy.value.clipboardClearSeconds : 0,
)

/** 推一条环境提示给 App.vue 的 toast */
function announce(message: string): void {
  notice.value = message
}

/** 立即落盘：窗口失焦、页面隐藏、退出前调用，避免丢最后一个输入窗口 */
async function saveNow(): Promise<void> {
  if (!isTauri()) return
  clearTimeout(draftTimer)
  draftTimer = undefined
  await invoke('save_note', { text: realText.value }).catch(() => {})
}

/**
 * 启动时从磁盘读回上次正文。
 * 磁盘文件优先于 localStorage；文件不存在而本地有旧内容时做一次迁移。
 */
async function hydrateNote(): Promise<void> {
  if (!isTauri()) {
    notePath.value = '浏览器预览模式不会写入本地文件'
    restored.value = true
    return
  }
  const snapshot = await invoke<NoteSnapshot>('load_note').catch(() => null)
  const stored = snapshot?.text ?? ''

  if (realText.value !== bootText) {
    // 恢复完成前用户已经在输入：以当前输入为准，立即写盘
    await saveNow()
  } else if (stored) {
    if (stored !== realText.value) realText.value = stored
  } else if (bootText) {
    // 首次升级：把 localStorage 里的旧内容迁移成笔记文件
    await saveNow()
  }

  const path = await invoke<string>('note_path').catch(() => '')
  if (path) notePath.value = path
  restored.value = true
}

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

/** 托盘/快捷键切换顺序：普通 → 盲打 → 伪装 → 普通 */
function toggleMode(): void {
  const order: Mode[] = ['plain', 'blind', 'mimic']
  const index = order.indexOf(mode.value)
  setMode(order[(index + 1) % order.length])
}

function clearText(): void {
  if (realText.value.length === 0) return
  realText.value = ''
  focusToken.value += 1
  // 清空后立即落盘，避免重启后把旧内容“恢复”回来
  void saveNow()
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

/** 安全模式：切回盲打、落盘、清空剪贴板、隐藏窗口 */
async function safeMode(): Promise<void> {
  mode.value = 'blind'
  focusToken.value += 1
  await saveNow()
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
    privacy,
    clipboardClearDelay,
    notice,
    focusToken,
    revealing,
    revealHold,
    notePath,
    restored,
    applyTheme,
    hydrateNote,
    saveNow,
    setMode,
    toggleMode,
    clearText,
    toggleTheme,
    setShortcuts,
    safeMode,
    startReveal,
    endReveal,
    announce,
    resetTemplate: () => {
      mimicTemplate.value = DEFAULT_MIMIC_TEMPLATE
      templateOffset.value = 0
    },
  }
}
