<script setup lang="ts">
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import ModeSwitch from './ModeSwitch.vue'
import { useNote } from '../composables/useNote'

defineProps<{ settingsMode: boolean }>()
const emit = defineEmits<{ copy: []; clear: []; openSettings: []; closeSettings: [] }>()

const { mode, charCount, theme, toggleTheme } = useNote()

const iconButton =
  'flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-slate-500 transition-colors hover:bg-slate-900/5 hover:text-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-400/60 dark:text-slate-400 dark:hover:bg-white/10 dark:hover:text-slate-100'

function minimize(): void {
  if (isTauri()) void getCurrentWindow().minimize()
}

/** 与关闭按钮一致：收进托盘，不退出进程 */
function hideToTray(): void {
  if (isTauri()) void getCurrentWindow().hide()
}
</script>

<template>
  <header
    data-tauri-drag-region
    class="flex h-9 shrink-0 select-none items-center gap-1 border-b border-slate-200/70 bg-slate-50 pl-2 dark:border-white/10 dark:bg-slate-950"
  >
    <template v-if="settingsMode">
      <button type="button" :class="iconButton" aria-label="返回" title="返回" @click="emit('closeSettings')">
        <svg viewBox="0 0 16 16" class="h-3.5 w-3.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
          <path d="M10 3 5 8l5 5" />
        </svg>
      </button>
      <span class="text-[13px] font-medium text-slate-700 dark:text-slate-200">设置</span>
      <div class="flex-1 self-stretch" data-tauri-drag-region />
    </template>

    <template v-else>
      <span
        class="h-1.5 w-1.5 shrink-0 rounded-full"
        :class="
          mode === 'mimic' ? 'bg-violet-500' : mode === 'blind' ? 'bg-blue-500' : 'bg-emerald-500'
        "
        aria-hidden="true"
      />
      <span
        data-tauri-drag-region
        class="hidden shrink-0 text-[13px] font-semibold tracking-tight text-slate-700 min-[400px]:inline dark:text-slate-200"
      >
        BlankNote
      </span>
      <template v-if="charCount > 0">
        <span
          class="mx-0.5 hidden h-3 w-px shrink-0 bg-slate-300 min-[460px]:block dark:bg-white/20"
          aria-hidden="true"
        />
        <span
          data-tauri-drag-region
          class="hidden shrink-0 text-[10px] tabular-nums text-slate-400 min-[460px]:inline dark:text-slate-500"
        >
          {{ charCount }} 字
        </span>
      </template>
      <ModeSwitch class="ml-0.5" />
      <div class="flex-1 self-stretch" data-tauri-drag-region />
    </template>

    <template v-if="!settingsMode">
      <div class="flex shrink-0 items-center gap-0.5">
        <button type="button" :class="iconButton" aria-label="复制原文" title="复制原文" @click="emit('copy')">
          <svg viewBox="0 0 16 16" class="h-3.5 w-3.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round">
            <rect x="5.5" y="5.5" width="8" height="8" rx="1.6" />
            <path d="M10.5 3.5a1.6 1.6 0 0 0-1.6-1.6H4.1A1.6 1.6 0 0 0 2.5 3.5v4.8c0 .9.7 1.6 1.6 1.6" stroke-linecap="round" />
          </svg>
        </button>
        <button type="button" :class="iconButton" aria-label="清空" title="清空" @click="emit('clear')">
          <svg viewBox="0 0 16 16" class="h-3.5 w-3.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
            <path d="M2.8 4.6h10.4M6.4 4.6V3.2c0-.4.3-.7.7-.7h1.8c.4 0 .7.3.7.7v1.4M4.4 4.6l.6 8c0 .5.4.8.9.8h4.2c.5 0 .9-.3.9-.8l.6-8" />
          </svg>
        </button>
        <button
          type="button"
          :class="iconButton"
          :aria-label="theme === 'dark' ? '切换浅色模式' : '切换深色模式'"
          :title="theme === 'dark' ? '浅色模式' : '深色模式'"
          @click="toggleTheme"
        >
          <svg v-if="theme === 'dark'" viewBox="0 0 16 16" class="h-3.5 w-3.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round">
            <circle cx="8" cy="8" r="2.7" />
            <path d="M8 1.8v1.2M8 13v1.2M1.8 8h1.2M13 8h1.2M3.6 3.6l.9.9M11.5 11.5l.9.9M12.4 3.6l-.9.9M4.5 11.5l-.9.9" />
          </svg>
          <svg v-else viewBox="0 0 16 16" class="h-3.5 w-3.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round">
            <path d="M13.4 9.9A5.7 5.7 0 0 1 6.1 2.6a5.8 5.8 0 1 0 7.3 7.3Z" />
          </svg>
        </button>
        <button type="button" :class="iconButton" aria-label="设置" title="设置" @click="emit('openSettings')">
          <svg viewBox="0 0 16 16" class="h-3.5 w-3.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round">
            <path d="M2.8 4.6h3.1M9.3 4.6h3.9M2.8 8h6.4M12.5 8h.7M2.8 11.4h1.7M7.9 11.4h5.3" />
            <circle cx="7.4" cy="4.6" r="1.4" />
            <circle cx="10.9" cy="8" r="1.4" />
            <circle cx="5.9" cy="11.4" r="1.4" />
          </svg>
        </button>
      </div>
    </template>

    <div class="ml-1 flex h-full shrink-0 items-center">
      <button
        type="button"
        class="flex h-full w-8 items-center justify-center text-slate-500 transition-colors hover:bg-slate-900/5 hover:text-slate-800 focus-visible:outline-none dark:text-slate-400 dark:hover:bg-white/10 dark:hover:text-slate-100"
        aria-label="最小化"
        title="最小化"
        @click="minimize"
      >
        <svg viewBox="0 0 16 16" class="h-3 w-3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round">
          <path d="M3.5 8h9" />
        </svg>
      </button>
      <button
        type="button"
        class="flex h-full w-8 items-center justify-center text-slate-500 transition-colors hover:bg-red-500 hover:text-white focus-visible:outline-none dark:text-slate-400"
        aria-label="隐藏到托盘"
        title="隐藏到托盘"
        @click="hideToTray"
      >
        <svg viewBox="0 0 16 16" class="h-3 w-3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round">
          <path d="M4 4l8 8M12 4l-8 8" />
        </svg>
      </button>
    </div>
  </header>
</template>
