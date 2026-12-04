import { ref } from 'vue'
import { isTauri } from '@tauri-apps/api/core'
import { getVersion } from '@tauri-apps/api/app'
import { check, type Update } from '@tauri-apps/plugin-updater'
import { relaunch } from '@tauri-apps/plugin-process'

const LAST_CHECK_KEY = 'yinjian:last-update-check'
const AUTO_CHECK_INTERVAL = 24 * 60 * 60 * 1000

const currentVersion = ref('')
const checking = ref(false)
const installing = ref(false)
const available = ref(false)
const updateVersion = ref('')
const updateNotes = ref('')
const updateDate = ref('')
const progress = ref(0)
const checkedAt = ref<number | null>(null)
const error = ref('')

let pending: Update | null = null

function formatError(cause: unknown): string {
  return cause instanceof Error ? cause.message : String(cause)
}

async function loadCurrentVersion(): Promise<void> {
  if (!isTauri()) return
  try {
    currentVersion.value = await getVersion()
  } catch {
    // 浏览器预览拿不到应用版本，留空即可
  }
}

async function releasePending(): Promise<void> {
  if (!pending) return
  const current = pending
  pending = null
  try {
    await current.close()
  } catch {
    // 安装后资源可能已被后端释放，忽略即可
  }
}

/** 检查更新；silent=true 时不把网络错误写进设置面板的提示 */
async function checkUpdate(options: { silent?: boolean } = {}): Promise<boolean> {
  if (checking.value || installing.value) return available.value
  if (!isTauri()) {
    if (!options.silent) error.value = '浏览器预览不支持更新检查'
    return false
  }

  checking.value = true
  error.value = ''
  await releasePending()

  try {
    const found = await check()
    checkedAt.value = Date.now()
    try {
      localStorage.setItem(LAST_CHECK_KEY, String(checkedAt.value))
    } catch {
      // 隐私模式下 localStorage 可能不可写，不影响本次结果
    }

    if (found) {
      pending = found
      available.value = true
      updateVersion.value = found.version
      updateNotes.value = found.body ?? ''
      updateDate.value = found.date ?? ''
    } else {
      available.value = false
      updateVersion.value = ''
      updateNotes.value = ''
      updateDate.value = ''
    }
    return available.value
  } catch (cause) {
    if (!options.silent) error.value = `检查失败：${formatError(cause)}`
    return false
  } finally {
    checking.value = false
    void loadCurrentVersion()
  }
}

/** 启动后延迟检查一次，24 小时内只自动检查一次；失败静默处理 */
function checkOnStartup(): void {
  if (!isTauri()) return
  let last = 0
  try {
    last = Number(localStorage.getItem(LAST_CHECK_KEY) || 0)
  } catch {
    // 忽略，按从未检查处理
  }
  if (Date.now() - last < AUTO_CHECK_INTERVAL) return
  setTimeout(() => void checkUpdate({ silent: true }), 3000)
}

/** 下载并安装；Windows 安装阶段会自动退出，macOS/Linux 装完尝试重启 */
async function installUpdate(): Promise<boolean> {
  if (!pending || installing.value) return false
  installing.value = true
  progress.value = 0
  error.value = ''
  let downloaded = 0
  let total = 0

  try {
    await pending.downloadAndInstall((event) => {
      if (event.event === 'Started') {
        total = event.data.contentLength ?? 0
      } else if (event.event === 'Progress') {
        downloaded += event.data.chunkLength
        progress.value = total > 0 ? Math.min(99, Math.round((downloaded * 100) / total)) : 0
      } else {
        progress.value = 100
      }
    })
    available.value = false
    void relaunch().catch(() => {
      // Windows 安装器接管后进程已退出，relaunch 失败属正常
    })
    return true
  } catch (cause) {
    error.value = `更新失败：${formatError(cause)}`
    return false
  } finally {
    installing.value = false
    pending = null
  }
}

function dismissUpdate(): void {
  void releasePending()
  available.value = false
  updateVersion.value = ''
  updateNotes.value = ''
  updateDate.value = ''
  progress.value = 0
}

export function useUpdater() {
  return {
    currentVersion,
    checking,
    installing,
    available,
    updateVersion,
    updateNotes,
    updateDate,
    progress,
    checkedAt,
    error,
    loadCurrentVersion,
    checkUpdate,
    checkOnStartup,
    installUpdate,
    dismissUpdate,
  }
}
