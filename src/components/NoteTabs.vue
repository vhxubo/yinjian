<script setup lang="ts">
import { nextTick, ref, type ComponentPublicInstance } from 'vue'
import { useNote } from '../composables/useNote'

const { notes, activeId, createNoteTab, selectNote, closeNoteTab, renameNote, announce } = useNote()

const renamingId = ref('')
const draft = ref('')
const renameInput = ref<HTMLInputElement | null>(null)

/**
 * tab 标签：只显示用户手动命名的标题，未命名时用序号。
 * 绝不从正文取内容 —— tab 一直可见，拿正文当标题等于把原文露在标签栏上。
 */
function label(note: { title: string }, index: number): string {
  const custom = note.title.trim()
  return custom || `笔记 ${index + 1}`
}

function setRenameInput(element: Element | ComponentPublicInstance | null): void {
  renameInput.value = element instanceof HTMLInputElement ? element : null
}

async function beginRename(id: string): Promise<void> {
  const note = notes.value.find((item) => item.id === id)
  if (!note) return
  selectNote(id)
  renamingId.value = id
  draft.value = note.title
  await nextTick()
  renameInput.value?.focus()
  renameInput.value?.select()
}

function commitRename(): void {
  if (!renamingId.value) return
  renameNote(renamingId.value, draft.value)
  renamingId.value = ''
}

function cancelRename(): void {
  renamingId.value = ''
}

function requestClose(id: string): void {
  if (renamingId.value === id) return
  if (!closeNoteTab(id)) announce('至少保留一个笔记')
}
</script>

<template>
  <div
    class="flex h-8 shrink-0 select-none items-stretch gap-1 border-b border-slate-200/70 bg-slate-100/80 pl-1.5 dark:border-white/10 dark:bg-slate-900/70"
  >
    <div
      class="flex min-w-0 shrink items-stretch gap-1 overflow-x-auto pt-1 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
    >
      <div
        v-for="(note, index) in notes"
        :key="note.id"
        class="group relative flex h-7 shrink-0 items-center gap-1 rounded-md px-2 text-[11px] transition-colors"
        :class="
          note.id === activeId
            ? 'bg-white text-slate-800 shadow-sm ring-1 ring-slate-200/80 dark:bg-slate-700/80 dark:text-white dark:ring-white/10'
            : 'text-slate-500 hover:bg-white/60 hover:text-slate-700 dark:text-slate-400 dark:hover:bg-white/10 dark:hover:text-slate-200'
        "
        :title="label(note, index)"
        role="tab"
        :aria-selected="note.id === activeId"
        @click="selectNote(note.id)"
        @dblclick="beginRename(note.id)"
        @mousedown.middle.prevent="requestClose(note.id)"
      >
        <input
          v-if="renamingId === note.id"
          :ref="setRenameInput"
          v-model="draft"
          type="text"
          class="w-24 rounded border border-blue-400 bg-white px-1 text-[11px] text-slate-800 outline-none dark:bg-slate-800 dark:text-slate-100"
          :placeholder="`笔记 ${index + 1}`"
          @click.stop
          @keydown.enter.prevent="commitRename"
          @keydown.esc.prevent="cancelRename"
          @blur="commitRename"
        />
        <span v-else class="max-w-32 truncate">{{ label(note, index) }}</span>

        <button
          v-if="notes.length > 1"
          type="button"
          class="flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded text-slate-400 transition-opacity hover:bg-slate-900/10 hover:text-slate-700 dark:text-slate-500 dark:hover:bg-white/15 dark:hover:text-slate-200"
          :class="note.id === activeId ? 'opacity-100' : 'opacity-0 group-hover:opacity-100'"
          :aria-label="`关闭 ${label(note, index)}`"
          :title="`关闭 ${label(note, index)}`"
          @click.stop="requestClose(note.id)"
        >
          <svg viewBox="0 0 16 16" class="h-2.5 w-2.5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round">
            <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />
          </svg>
        </button>
      </div>
    </div>

    <!-- 空白区可拖动窗口，tab 与按钮本身仍可点击 -->
    <div class="min-w-3 flex-1 self-stretch" data-tauri-drag-region />

    <button
      type="button"
      class="my-1 flex h-6 w-6 shrink-0 items-center justify-center self-center rounded-md text-slate-500 transition-colors hover:bg-white/70 hover:text-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-400/60 dark:text-slate-400 dark:hover:bg-white/10 dark:hover:text-slate-100"
      aria-label="新建笔记"
      title="新建笔记 (Ctrl+T)"
      @click="createNoteTab"
    >
      <svg viewBox="0 0 16 16" class="h-3 w-3" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round">
        <path d="M8 3.5v9M3.5 8h9" />
      </svg>
    </button>
  </div>
</template>
