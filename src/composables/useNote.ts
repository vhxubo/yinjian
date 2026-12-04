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

/** 单个笔记：tab 标签 + 正文 + 自己的展示模式 */
export interface NoteEntry {
  id: string
  /** 用户手动命名的标题；空字符串表示 tab 上用「笔记 N」占位 */
  title: string
  text: string
  /** 每个笔记记住自己上次的展示模式，切 tab 时一起切回去 */
  mode: Mode
  createdAt: number
  updatedAt: number
}

/** 后端 notes.json 的结构（v2：多笔记） */
export interface NotesSnapshot {
  version: number
  notes: NoteEntry[]
  activeId: string
}

const NOTES_VERSION = 2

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
  mode: 'yinjian:mode',
  /** v1 单笔记正文，仅用于升级迁移 */
  legacyText: 'yinjian:text',
  /** v2 多笔记快照 */
  notes: 'yinjian:notes',
  template: 'yinjian:template',
  offset: 'yinjian:offset',
  theme: 'yinjian:theme',
  shortcuts: 'yinjian:shortcuts',
  privacy: 'yinjian:privacy',
} as const

/** 改名前的键，由近到远；只回退读取，不再写入 */
const LEGACY_KEYS = [
  {
    mode: 'veilnote:mode',
    legacyText: 'veilnote:text',
    notes: 'veilnote:notes',
    template: 'veilnote:template',
    offset: 'veilnote:offset',
    theme: 'veilnote:theme',
    shortcuts: 'veilnote:shortcuts',
    privacy: 'veilnote:privacy',
  },
  {
    mode: 'blanknote:mode',
    legacyText: 'blanknote:text',
    notes: 'blanknote:notes',
    template: 'blanknote:template',
    offset: 'blanknote:offset',
    theme: 'blanknote:theme',
    shortcuts: 'blanknote:shortcuts',
    privacy: 'blanknote:privacy',
  },
] as const

function read<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key)
    return raw === null ? fallback : (JSON.parse(raw) as T)
  } catch {
    return fallback
  }
}

/** 先读新键，再依次回退旧键；升级后老数据不丢 */
function readFallback<T>(name: keyof typeof KEY, fallback: T): T {
  for (const key of [KEY[name], ...LEGACY_KEYS.map((group) => group[name])]) {
    const value = read<T | null>(key, null)
    if (value !== null) return value
  }
  return fallback
}

function write(key: string, value: unknown): void {
  try {
    localStorage.setItem(key, JSON.stringify(value))
  } catch {
    /* 存储不可用时静默降级 */
  }
}

function normalizeMode(raw: unknown, fallback: Mode = 'plain'): Mode {
  return raw === 'plain' || raw === 'blind' || raw === 'mimic' ? raw : fallback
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

function newId(): string {
  try {
    if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
      return crypto.randomUUID()
    }
  } catch {
    /* 老 WebView 没有 randomUUID，走下面的兜底 */
  }
  return `note-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`
}

function toTimestamp(raw: unknown): number {
  const numeric = typeof raw === 'number' ? raw : Number(raw)
  return Number.isFinite(numeric) && numeric > 0 ? numeric : Date.now()
}

function createNote(partial: Partial<NoteEntry> = {}): NoteEntry {
  const now = Date.now()
  return {
    id: partial.id || newId(),
    title: typeof partial.title === 'string' ? partial.title : '',
    text: typeof partial.text === 'string' ? partial.text : '',
    mode: normalizeMode(partial.mode),
    createdAt: toTimestamp(partial.createdAt ?? now),
    updatedAt: toTimestamp(partial.updatedAt ?? now),
  }
}

/**
 * 把磁盘/localStorage 里的快照收敛成可用状态：
 * 丢弃坏条目、补齐重复/缺失 id、activeId 指向不存在的笔记时回落到第一条。
 * 完全没有笔记时用旧版单笔记正文（若有）建一条，保证永远至少一个 tab。
 * 旧数据没有 mode 字段时用 fallbackMode（升级前的全局模式）补齐。
 */
function normalizeNotes(
  raw: Partial<NotesSnapshot> | null | undefined,
  fallbackText = '',
  fallbackMode: Mode = 'plain',
): { notes: NoteEntry[]; activeId: string } {
  const list = Array.isArray(raw?.notes) ? raw.notes : []
  const seen = new Set<string>()
  const notes: NoteEntry[] = []

  for (const item of list) {
    if (!item || typeof item !== 'object') continue
    const candidate = item as Partial<NoteEntry>
    let id = typeof candidate.id === 'string' ? candidate.id.trim() : ''
    if (!id || seen.has(id)) id = newId()
    seen.add(id)
    notes.push(
      createNote({
        id,
        title: candidate.title,
        text: candidate.text,
        mode: normalizeMode(candidate.mode, fallbackMode),
        createdAt: candidate.createdAt,
        updatedAt: candidate.updatedAt,
      }),
    )
  }

  if (notes.length === 0) notes.push(createNote({ text: fallbackText, mode: fallbackMode }))

  const activeId =
    typeof raw?.activeId === 'string' && notes.some((note) => note.id === raw.activeId)
      ? raw.activeId
      : notes[0].id

  return { notes, activeId }
}

// 单例状态：所有组件共享同一份笔记列表
/** 升级前的全局模式，只用于给没有 mode 字段的旧数据兜底 */
const legacyMode = normalizeMode(readFallback<unknown>('mode', 'plain'))
const storedSnapshot = readFallback<NotesSnapshot | null>('notes', null)
const legacyText = readFallback<string>('legacyText', '')
const bootState = normalizeNotes(storedSnapshot, legacyText, legacyMode)

const notes = ref<NoteEntry[]>(bootState.notes)
const activeId = ref<string>(bootState.activeId)
/** 磁盘恢复完成前用户已经改过内容 → 以当前状态为准，不再被旧文件覆盖 */
let mutated = false

const mimicTemplate = ref<string>(readFallback<string>('template', DEFAULT_MIMIC_TEMPLATE))
const templateOffset = ref<number>(readFallback<number>('offset', 0))
const theme = ref<'light' | 'dark'>(
  readFallback<'light' | 'dark'>('theme', 'light') === 'dark' ? 'dark' : 'light',
)
const shortcuts = ref<ShortcutSettings>({
  ...DEFAULT_SHORTCUTS,
  ...readFallback<Partial<ShortcutSettings>>('shortcuts', {}),
})
const privacy = ref<PrivacySettings>(
  normalizePrivacy(readFallback<Partial<PrivacySettings> | null>('privacy', null)),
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

const activeNote = computed<NoteEntry>(
  () => notes.value.find((note) => note.id === activeId.value) ?? notes.value[0],
)

/**
 * 当前 tab 的正文。子组件当作普通的 string ref 使用，
 * 写入时落回 activeNote，切换 tab 即切换整份正文。
 */
const realText = computed<string>({
  get: () => activeNote.value?.text ?? '',
  set: (value) => {
    const note = activeNote.value
    if (!note || note.text === value) return
    note.text = value
    note.updatedAt = Date.now()
    mutated = true
  },
})

/**
 * 当前 tab 的展示模式。模式跟着笔记走：
 * 切 tab 就换成那条笔记上次的模式，写入也只改当前笔记。
 */
const mode = computed<Mode>({
  get: () => activeNote.value?.mode ?? 'plain',
  set: (value) => {
    const note = activeNote.value
    if (!note || note.mode === value) return
    note.mode = value
    mutated = true
  },
})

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
let localTimer: ReturnType<typeof setTimeout> | undefined

function snapshot(): NotesSnapshot {
  return { version: NOTES_VERSION, notes: notes.value, activeId: activeId.value }
}

/**
 * 每次改动：localStorage 延时镜像（浏览器预览/兜底），
 * Tauri 下再把整份快照推给后端内存，真正的磁盘写入由后端定时完成。
 */
watch(
  [notes, activeId],
  () => {
    clearTimeout(localTimer)
    localTimer = setTimeout(() => write(KEY.notes, snapshot()), 200)
    if (!isTauri()) return
    clearTimeout(draftTimer)
    draftTimer = setTimeout(() => {
      void invoke('notes_draft', { notes: notes.value, activeId: activeId.value }).catch(() => {})
    }, 120)
  },
  { deep: true },
)

// 模式已随笔记持久化；这个旧键只作为迁移兜底，不再写入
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
  await invoke('save_notes', { notes: notes.value, activeId: activeId.value }).catch(() => {})
}

/**
 * 启动时从磁盘读回全部笔记。
 * 磁盘文件优先于 localStorage；文件不存在而本地有内容时做一次迁移。
 */
async function hydrateNotes(): Promise<void> {
  if (!isTauri()) {
    notePath.value = '浏览器预览模式不会写入本地文件'
    restored.value = true
    return
  }
  const remote = await invoke<NotesSnapshot>('load_notes').catch(() => null)

  if (mutated) {
    // 恢复完成前用户已经在输入：以当前输入为准，立即写盘
    await saveNow()
  } else if (remote && Array.isArray(remote.notes) && remote.notes.length > 0) {
    const incoming = normalizeNotes(remote, '', legacyMode)
    const changed =
      incoming.activeId !== activeId.value ||
      JSON.stringify(incoming.notes) !== JSON.stringify(notes.value)
    if (changed) {
      notes.value = incoming.notes
      activeId.value = incoming.activeId
    }
  } else {
    // 磁盘上没有笔记文件：把 localStorage 里的内容（含旧版单笔记）迁移成文件
    await saveNow()
  }

  const path = await invoke<string>('notes_path').catch(() => '')
  if (path) notePath.value = path
  restored.value = true
}

// 同步状态给 Rust，托盘菜单据此切换模式/判断当前笔记是否可清空
let syncTimer: ReturnType<typeof setTimeout> | undefined
watch(
  [mode, realText],
  () => {
    if (!isTauri()) return
    clearTimeout(syncTimer)
    syncTimer = setTimeout(() => {
      void invoke('sync_state', {
        noteMode: mode.value,
        hasText: realText.value.length > 0,
      }).catch(() => {})
    }, 120)
  },
  { immediate: false },
)

// 模式跟着笔记走：切 tab 时把当前 tab 的模式同步给托盘，菜单轮转才不会错位
watch(mode, (value) => {
  if (!isTauri()) return
  void invoke('set_mode', { noteMode: value }).catch(() => {})
})

function applyTheme(): void {
  document.documentElement.classList.toggle('dark', theme.value === 'dark')
}

function setMode(next: Mode): void {
  if (mode.value === next) return
  mode.value = next
  focusToken.value += 1
}

/** 托盘/快捷键切换顺序：普通 → 盲打 → 伪装 → 普通 */
function toggleMode(): void {
  const order: Mode[] = ['plain', 'blind', 'mimic']
  const index = order.indexOf(mode.value)
  setMode(order[(index + 1) % order.length])
}

/** 新建一个空笔记并切过去，模式沿用当前 tab（切过去不会突然变成普通模式） */
function createNoteTab(): string {
  const note = createNote({ mode: mode.value })
  notes.value.push(note)
  activeId.value = note.id
  focusToken.value += 1
  mutated = true
  return note.id
}

function selectNote(id: string): void {
  if (activeId.value === id || !notes.value.some((note) => note.id === id)) return
  activeId.value = id
  focusToken.value += 1
}

/** 关闭 tab；至少保留一个笔记，关最后一个时返回 false */
function closeNoteTab(id: string): boolean {
  if (notes.value.length <= 1) return false
  const index = notes.value.findIndex((note) => note.id === id)
  if (index < 0) return false

  const wasActive = activeId.value === id
  notes.value.splice(index, 1)
  if (wasActive) {
    activeId.value = notes.value[Math.min(index, notes.value.length - 1)].id
    focusToken.value += 1
  }
  mutated = true
  return true
}

/** 重命名：空标题表示恢复「跟随正文首行」 */
function renameNote(id: string, title: string): void {
  const note = notes.value.find((item) => item.id === id)
  if (!note) return
  const next = title.trim()
  if (note.title === next) return
  note.title = next
  mutated = true
}

/** Ctrl+Tab / Ctrl+Shift+Tab：在 tab 之间循环 */
function cycleNote(direction = 1): void {
  if (notes.value.length < 2) return
  const index = notes.value.findIndex((note) => note.id === activeId.value)
  const nextIndex = (index + direction + notes.value.length) % notes.value.length
  selectNote(notes.value[nextIndex].id)
}

function clearText(): void {
  const note = activeNote.value
  if (!note || note.text.length === 0) return
  note.text = ''
  note.updatedAt = Date.now()
  mutated = true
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
    notes,
    activeId,
    activeNote,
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
    hydrateNotes,
    saveNow,
    setMode,
    toggleMode,
    createNoteTab,
    selectNote,
    closeNoteTab,
    renameNote,
    cycleNote,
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
