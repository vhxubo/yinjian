<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue'
import TitleBar from './components/TitleBar.vue'
import NoteTabs from './components/NoteTabs.vue'
import PlainInput from './components/PlainInput.vue'
import BlindInput from './components/BlindInput.vue'
import MimicInput from './components/MimicInput.vue'
import RevealOverlay from './components/RevealOverlay.vue'
import SettingsPanel from './components/SettingsPanel.vue'
import { useNote } from './composables/useNote'
import { useTauriBridge } from './composables/useTauriBridge'
import { usePrivacyGuard } from './composables/usePrivacyGuard'
import { useUpdater } from './composables/useUpdater'
import { copyRealText } from './lib/clipboard'

const {
  mode,
  realText,
  notes,
  activeId,
  clearText,
  restored,
  notice,
  createNoteTab,
  closeNoteTab,
  selectNote,
  cycleNote,
} = useNote()

const settingsOpen = ref(false)
const toast = ref('')
let toastTimer: ReturnType<typeof setTimeout> | undefined

const { checkUpdate, checkOnStartup, available, updateVersion } = useUpdater()
useTauriBridge({
  onCheckUpdate: () => {
    settingsOpen.value = true
    void checkUpdate()
  },
})
// 空闲自动隐蔽 + 失焦切盲打
usePrivacyGuard()

function notify(message: string): void {
  toast.value = message
  clearTimeout(toastTimer)
  toastTimer = setTimeout(() => (toast.value = ''), 1600)
}

async function copyAll(): Promise<void> {
  if (realText.value.length === 0) {
    notify('暂无内容')
    return
  }
  const ok = await copyRealText(realText.value)
  notify(ok ? '已复制原文' : '复制失败')
}

function clearAll(): void {
  if (realText.value.length === 0) return
  clearText()
  notify('已清空')
}

/** 设置面板按 Esc 关闭；Ctrl/Cmd 组合键负责 tab 管理 */
function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && settingsOpen.value) {
    settingsOpen.value = false
    return
  }
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return

  const key = event.key.toLowerCase()
  // Ctrl+T 新建
  if (key === 't' && !event.shiftKey) {
    event.preventDefault()
    createNoteTab()
    return
  }
  // Ctrl+W 关闭当前 tab；只剩一个时保留
  if (key === 'w' && !event.shiftKey) {
    event.preventDefault()
    if (!closeNoteTab(activeId.value)) notify('至少保留一个笔记')
    return
  }
  // Ctrl+Tab / Ctrl+Shift+Tab 左右循环
  if (key === 'tab') {
    event.preventDefault()
    cycleNote(event.shiftKey ? -1 : 1)
    return
  }
  // Ctrl+1…9 直接跳转
  if (!event.shiftKey && key >= '1' && key <= '9') {
    const target = notes.value[Number(key) - 1]
    if (target) {
      event.preventDefault()
      selectNote(target.id)
    }
  }
}

/** 焦点不在输入框时，Ctrl/Cmd+C 也强制写入原文 */
function onDocumentCopy(event: ClipboardEvent): void {
  if (event.defaultPrevented || realText.value.length === 0) return
  const target = event.target as HTMLElement | null
  if (target?.tagName === 'TEXTAREA' || target?.tagName === 'INPUT') return
  event.preventDefault()
  void copyRealText(realText.value, event.clipboardData)
}

/** 自动检查发现新版本时给一句轻提示，详情在设置面板 */
watch(available, (found) => {
  if (found) notify(`发现新版本 ${updateVersion.value}，可在设置中更新`)
})

/** 磁盘恢复完成后给一句确认，让“上次的内容还在”可见 */
watch(restored, (done) => {
  if (done && realText.value.length > 0) notify('已恢复上次内容')
})

/** 自动隐蔽 / 剪贴板自清等后台动作，用同一条 toast 反馈 */
watch(notice, (message) => {
  if (!message) return
  notify(message)
  notice.value = ''
})

onMounted(() => {
  document.addEventListener('copy', onDocumentCopy)
  document.addEventListener('keydown', onKeydown)
  checkOnStartup()
})
onUnmounted(() => {
  document.removeEventListener('copy', onDocumentCopy)
  document.removeEventListener('keydown', onKeydown)
  clearTimeout(toastTimer)
})
</script>

<template>
  <div
    class="relative flex h-full flex-col overflow-hidden bg-slate-50 text-slate-800 dark:bg-slate-950 dark:text-slate-100"
    :class="`mode-${mode}`"
  >
    <TitleBar
      :settings-mode="settingsOpen"
      @copy="copyAll"
      @clear="clearAll"
      @open-settings="settingsOpen = true"
      @close-settings="settingsOpen = false"
    />

    <NoteTabs />

    <main class="relative min-h-0 flex-1">
      <PlainInput v-if="mode === 'plain'" />
      <BlindInput v-else-if="mode === 'blind'" />
      <MimicInput v-else />
      <!-- 按住快捷键查看原文：覆盖在编辑区之上，松开立即消失 -->
      <RevealOverlay />
      <SettingsPanel :open="settingsOpen" />
    </main>

    <Transition
      enter-active-class="transition-opacity duration-150"
      leave-active-class="transition-opacity duration-150"
      enter-from-class="opacity-0"
      leave-to-class="opacity-0"
    >
      <div
        v-if="toast"
        class="pointer-events-none absolute bottom-5 left-1/2 z-40 -translate-x-1/2 rounded-full bg-slate-800/90 px-3 py-1 text-[11px] text-white shadow-lg dark:bg-slate-200/90 dark:text-slate-900"
      >
        {{ toast }}
      </div>
    </Transition>
  </div>
</template>
