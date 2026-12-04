<script setup lang="ts">
import { useNote, type Mode } from '../composables/useNote'

const { mode, setMode } = useNote()

const options: Array<{ value: Mode; label: string }> = [
  { value: 'plain', label: '普通' },
  { value: 'blind', label: '盲打' },
  { value: 'mimic', label: '伪装' },
]
</script>

<template>
  <div
    class="inline-flex shrink-0 items-center gap-0.5 rounded-md bg-slate-200/70 p-0.5 dark:bg-white/10"
    role="tablist"
    aria-label="输入模式"
  >
    <button
      v-for="option in options"
      :key="option.value"
      type="button"
      role="tab"
      :aria-selected="mode === option.value"
      class="h-5 rounded px-1.5 text-[11px] leading-none transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-400/60"
      :class="
        mode === option.value
          ? 'bg-white font-medium text-slate-800 shadow-sm dark:bg-slate-700 dark:text-white'
          : 'text-slate-500 hover:text-slate-700 dark:text-slate-400 dark:hover:text-slate-200'
      "
      @click="setMode(option.value)"
    >
      {{ option.label }}
    </button>
  </div>
</template>
