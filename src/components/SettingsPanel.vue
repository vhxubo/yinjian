<script setup lang="ts">
import { ref, watch } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { clampNumber, useNote, type ShortcutSettings } from '../composables/useNote'
import { useUpdater } from '../composables/useUpdater'
import { MIMIC_PRESETS } from '../lib/mimic'
import ToggleSwitch from './ToggleSwitch.vue'

const props = defineProps<{ open: boolean }>()
const {
  mimicTemplate,
  templateOffset,
  shortcuts,
  setShortcuts,
  resetTemplate,
  notePath,
  saveNow,
  privacy,
} = useNote()

const {
  currentVersion,
  checking,
  installing,
  available,
  updateVersion,
  updateNotes,
  updateDate,
  progress,
  checkedAt,
  error: updateError,
  loadCurrentVersion,
  checkUpdate,
  installUpdate,
  dismissUpdate,
} = useUpdater()
void loadCurrentVersion()

const draft = ref<ShortcutSettings>({ ...shortcuts.value })
const error = ref('')
const saved = ref(false)
const saveHint = ref('')

watch(
  shortcuts,
  (value) => {
    draft.value = { ...value }
  },
  { deep: true },
)

function applyPreset(template: string): void {
  mimicTemplate.value = template
  templateOffset.value = 0
}

/** 试一下：让后端做一次定时查看，确认覆盖层能正常展示原文 */
function tryReveal(): void {
  if (isTauri()) void invoke('reveal_now').catch(() => {})
}

/** 数字输入失焦后收敛到合法区间，避免 0 分钟、空值或手滑多打个 0 */
function clampIdleMinutes(): void {
  privacy.value.idleMinutes = clampNumber(privacy.value.idleMinutes, 1, 120, 5)
}

function clampClipboardSeconds(): void {
  privacy.value.clipboardClearSeconds = clampNumber(privacy.value.clipboardClearSeconds, 5, 600, 30)
}

/** 手动触发一次立即保存，给「已经写进去了」一个确定反馈 */
async function saveNowManual(): Promise<void> {
  saveHint.value = '保存中…'
  await saveNow()
  saveHint.value = '已保存'
  setTimeout(() => (saveHint.value = ''), 1600)
}

async function saveShortcuts(): Promise<void> {
  error.value = ''
  saved.value = false
  if (!draft.value.toggle.trim() || !draft.value.safe.trim() || !draft.value.peek.trim()) {
    error.value = '快捷键不能为空'
    return
  }
  const failure = await setShortcuts({
    toggle: draft.value.toggle.trim(),
    safe: draft.value.safe.trim(),
    peek: draft.value.peek.trim(),
  })
  if (failure) {
    error.value = `注册失败：${failure}`
    return
  }
  saved.value = true
  setTimeout(() => (saved.value = false), 1800)
}
</script>

<template>
  <Transition
    enter-active-class="transition-opacity duration-150"
    leave-active-class="transition-opacity duration-150"
    enter-from-class="opacity-0"
    leave-to-class="opacity-0"
  >
    <div
      v-if="props.open"
      class="absolute inset-0 z-30 flex flex-col bg-white dark:bg-slate-900"
      role="dialog"
      aria-label="设置"
    >
      <div class="min-h-0 flex-1 space-y-6 overflow-y-auto px-4 py-4 text-sm">
        <section class="space-y-2">
          <h3 class="text-[11px] font-medium tracking-wide text-slate-400 dark:text-slate-500">伪装文案</h3>
          <div class="flex flex-wrap gap-1.5">
            <button
              v-for="preset in MIMIC_PRESETS"
              :key="preset.id"
              type="button"
              class="rounded-md border border-slate-200 px-2 py-0.5 text-[11px] text-slate-600 transition-colors hover:border-blue-400 hover:text-blue-600 dark:border-slate-700 dark:text-slate-300 dark:hover:border-blue-500/60"
              @click="applyPreset(preset.template)"
            >
              {{ preset.label }}
            </button>
            <button
              type="button"
              class="rounded-md border border-slate-200 px-2 py-0.5 text-[11px] text-slate-600 transition-colors hover:border-blue-400 hover:text-blue-600 dark:border-slate-700 dark:text-slate-300 dark:hover:border-blue-500/60"
              @click="resetTemplate"
            >
              默认
            </button>
          </div>
          <textarea
            v-model="mimicTemplate"
            class="plain-input h-24 w-full resize-none rounded-lg border border-slate-200 bg-slate-50 p-2.5 text-xs leading-5 focus:border-blue-400 focus:outline-none dark:border-slate-700 dark:bg-slate-800 dark:focus:border-blue-500"
            spellcheck="false"
            aria-label="自定义伪装文案"
          />
          <div class="flex items-center gap-2">
            <label class="text-[11px] text-slate-500 dark:text-slate-400" for="offset">起始偏移</label>
            <input
              id="offset"
              v-model.number="templateOffset"
              type="number"
              class="plain-input w-20 rounded-md border border-slate-200 bg-slate-50 px-2 py-1 text-xs focus:border-blue-400 focus:outline-none dark:border-slate-700 dark:bg-slate-800 dark:focus:border-blue-500"
            />
          </div>
        </section>

        <section class="space-y-2">
          <h3 class="text-[11px] font-medium tracking-wide text-slate-400 dark:text-slate-500">快捷键</h3>
          <label class="block text-[11px] text-slate-500 dark:text-slate-400">
            显示 / 隐藏窗口
            <input
              v-model="draft.toggle"
              type="text"
              class="plain-input mt-1 w-full rounded-md border border-slate-200 bg-slate-50 px-2 py-1.5 text-xs focus:border-blue-400 focus:outline-none dark:border-slate-700 dark:bg-slate-800 dark:focus:border-blue-500"
              placeholder="Alt+Shift+B"
            />
          </label>
          <label class="block text-[11px] text-slate-500 dark:text-slate-400">
            一键安全（清剪贴板 + 隐藏）
            <input
              v-model="draft.safe"
              type="text"
              class="plain-input mt-1 w-full rounded-md border border-slate-200 bg-slate-50 px-2 py-1.5 text-xs focus:border-blue-400 focus:outline-none dark:border-slate-700 dark:bg-slate-800 dark:focus:border-blue-500"
              placeholder="Ctrl+Shift+H"
            />
          </label>
          <label class="block text-[11px] text-slate-500 dark:text-slate-400">
            按住查看原文（按下显示全部原文，松开立即隐藏）
            <input
              v-model="draft.peek"
              type="text"
              class="plain-input mt-1 w-full rounded-md border border-slate-200 bg-slate-50 px-2 py-1.5 text-xs focus:border-blue-400 focus:outline-none dark:border-slate-700 dark:bg-slate-800 dark:focus:border-blue-500"
              placeholder="Alt+Shift+P"
            />
          </label>
          <div class="flex items-center gap-3 pt-1">
            <button
              type="button"
              class="rounded-md bg-blue-600 px-2.5 py-1 text-[11px] font-medium text-white transition-colors hover:bg-blue-500"
              @click="saveShortcuts"
            >
              应用
            </button>
            <button
              type="button"
              class="rounded-md border border-slate-200 px-2.5 py-1 text-[11px] text-slate-600 transition-colors hover:border-blue-400 hover:text-blue-600 dark:border-slate-700 dark:text-slate-300 dark:hover:border-blue-500/60"
              @click="tryReveal"
            >
              试一下
            </button>
            <span v-if="error" class="text-[11px] text-red-500">{{ error }}</span>
            <span v-else-if="saved" class="text-[11px] text-green-600 dark:text-green-500">已生效</span>
          </div>
        </section>

        <section class="space-y-3">
          <h3 class="text-[11px] font-medium tracking-wide text-slate-400 dark:text-slate-500">隐私</h3>

          <div class="flex items-start justify-between gap-3">
            <div class="min-w-0 flex-1">
              <p class="text-xs text-slate-600 dark:text-slate-300">空闲自动隐蔽</p>
              <p class="mt-0.5 text-[10px] leading-4 text-slate-400 dark:text-slate-500">
                普通模式下无操作达到设定时长，自动切到盲打，防止忘记切模式
              </p>
            </div>
            <ToggleSwitch v-model="privacy.idleEnabled" label="空闲自动隐蔽" />
          </div>
          <div v-if="privacy.idleEnabled" class="flex items-center gap-2">
            <input
              v-model.number="privacy.idleMinutes"
              type="number"
              min="1"
              max="120"
              class="plain-input w-16 rounded-md border border-slate-200 bg-slate-50 px-2 py-1 text-xs focus:border-blue-400 focus:outline-none dark:border-slate-700 dark:bg-slate-800 dark:focus:border-blue-500"
              aria-label="空闲分钟数"
              @change="clampIdleMinutes"
            />
            <span class="text-[11px] text-slate-500 dark:text-slate-400">分钟后切盲打</span>
          </div>

          <div class="flex items-start justify-between gap-3">
            <div class="min-w-0 flex-1">
              <p class="text-xs text-slate-600 dark:text-slate-300">失焦立即切盲打</p>
              <p class="mt-0.5 text-[10px] leading-4 text-slate-400 dark:text-slate-500">
                切到其他窗口时立刻隐藏原文，回来再手动切回普通
              </p>
            </div>
            <ToggleSwitch v-model="privacy.blurToBlind" label="失焦立即切盲打" />
          </div>

          <div class="flex items-start justify-between gap-3">
            <div class="min-w-0 flex-1">
              <p class="text-xs text-slate-600 dark:text-slate-300">复制后自动清除剪贴板</p>
              <p class="mt-0.5 text-[10px] leading-4 text-slate-400 dark:text-slate-500">
                到点后仅在剪贴板仍是这段原文时清空，中途复制别的内容不会误删
              </p>
            </div>
            <ToggleSwitch v-model="privacy.clipboardClearEnabled" label="复制后自动清除剪贴板" />
          </div>
          <div v-if="privacy.clipboardClearEnabled" class="flex items-center gap-2">
            <input
              v-model.number="privacy.clipboardClearSeconds"
              type="number"
              min="5"
              max="600"
              class="plain-input w-16 rounded-md border border-slate-200 bg-slate-50 px-2 py-1 text-xs focus:border-blue-400 focus:outline-none dark:border-slate-700 dark:bg-slate-800 dark:focus:border-blue-500"
              aria-label="剪贴板清除秒数"
              @change="clampClipboardSeconds"
            />
            <span class="text-[11px] text-slate-500 dark:text-slate-400">秒后清除</span>
          </div>
        </section>

        <section class="space-y-2">
          <h3 class="text-[11px] font-medium tracking-wide text-slate-400 dark:text-slate-500">更新</h3>
          <div class="flex flex-wrap items-center gap-2">
            <span class="text-[11px] text-slate-500 dark:text-slate-400">
              当前版本 v{{ currentVersion || '—' }}
            </span>
            <button
              type="button"
              class="rounded-md border border-slate-200 px-2.5 py-1 text-[11px] text-slate-600 transition-colors hover:border-blue-400 hover:text-blue-600 disabled:opacity-50 dark:border-slate-700 dark:text-slate-300 dark:hover:border-blue-500/60"
              :disabled="checking || installing"
              @click="checkUpdate()"
            >
              {{ checking ? '检查中…' : '检查更新' }}
            </button>
            <span
              v-if="checkedAt && !available && !checking"
              class="text-[11px] text-slate-400 dark:text-slate-500"
            >
              已是最新版本
            </span>
          </div>

          <div
            v-if="available"
            class="space-y-2 rounded-md border border-blue-200 bg-blue-50 px-2.5 py-2 dark:border-blue-500/30 dark:bg-blue-500/10"
          >
            <p class="text-xs font-medium text-slate-700 dark:text-slate-200">
              发现新版本 v{{ updateVersion }}
              <span v-if="updateDate" class="font-normal text-slate-400 dark:text-slate-500">
                · {{ updateDate.slice(0, 10) }}
              </span>
            </p>
            <p
              v-if="updateNotes"
              class="max-h-24 overflow-y-auto whitespace-pre-wrap text-[11px] leading-4 text-slate-500 dark:text-slate-400"
            >
              {{ updateNotes }}
            </p>
            <div class="flex flex-wrap items-center gap-2">
              <button
                type="button"
                class="rounded-md bg-blue-600 px-2.5 py-1 text-[11px] font-medium text-white transition-colors hover:bg-blue-500 disabled:opacity-50"
                :disabled="installing"
                @click="installUpdate()"
              >
                下载并安装
              </button>
              <button
                type="button"
                class="rounded-md border border-slate-200 px-2.5 py-1 text-[11px] text-slate-600 transition-colors hover:border-blue-400 hover:text-blue-600 disabled:opacity-50 dark:border-slate-700 dark:text-slate-300 dark:hover:border-blue-500/60"
                :disabled="installing"
                @click="dismissUpdate"
              >
                稍后
              </button>
              <span v-if="installing" class="text-[11px] text-slate-500 dark:text-slate-400">
                下载中 {{ progress }}%
              </span>
            </div>
          </div>

          <p v-if="updateError" class="text-[11px] text-red-500">{{ updateError }}</p>
        </section>

        <section class="space-y-2">
          <h3 class="text-[11px] font-medium tracking-wide text-slate-400 dark:text-slate-500">存储</h3>
          <p class="text-[11px] leading-5 text-slate-500 dark:text-slate-400">
            所有 tab 的笔记一起保存到同一个本地文件，正常退出或异常关闭后，下次启动会自动恢复。
          </p>
          <div
            class="break-all rounded-md border border-slate-200 bg-slate-50 px-2 py-1.5 font-mono text-[10px] leading-4 text-slate-500 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-400"
          >
            {{ notePath || '读取中…' }}
          </div>
          <div class="flex items-center gap-3">
            <button
              type="button"
              class="rounded-md border border-slate-200 px-2.5 py-1 text-[11px] text-slate-600 transition-colors hover:border-blue-400 hover:text-blue-600 dark:border-slate-700 dark:text-slate-300 dark:hover:border-blue-500/60"
              @click="saveNowManual"
            >
              立即保存
            </button>
            <span v-if="saveHint" class="text-[11px] text-slate-500 dark:text-slate-400">
              {{ saveHint }}
            </span>
          </div>
        </section>
      </div>

    </div>
  </Transition>
</template>
