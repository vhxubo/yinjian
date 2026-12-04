<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { useNote } from '../composables/useNote'
import { copyRealText, sliceBySelection } from '../lib/clipboard'

const { realText, focusToken } = useNote()
const input = ref<HTMLTextAreaElement | null>(null)

function focus(): void {
  input.value?.focus()
}

watch(focusToken, focus)
onMounted(focus)

function onInput(event: Event): void {
  const element = event.target as HTMLTextAreaElement
  // 输入法组合过程中的临时文本不写入状态，compositionend 后的最终 input 才提交
  const inputEvent = event as InputEvent
  if (inputEvent.isComposing) return
  realText.value = element.value
}

function onCopy(event: ClipboardEvent): void {
  const element = input.value
  if (!element) return
  event.preventDefault()
  void copyRealText(sliceBySelection(element, realText.value), event.clipboardData)
}

function onCut(event: ClipboardEvent): void {
  const element = input.value
  if (!element) return
  event.preventDefault()
  void copyRealText(sliceBySelection(element, realText.value), event.clipboardData)
  const { selectionStart: start, selectionEnd: end } = element
  realText.value = realText.value.slice(0, start) + realText.value.slice(end)
}
</script>

<template>
  <textarea
    ref="input"
    class="editor-layer stealth-input absolute inset-0 z-10"
    :value="realText"
    spellcheck="false"
    autocomplete="off"
    autocapitalize="off"
    autocorrect="off"
    aria-label="盲打输入区，内容不可见"
    @input="onInput"
    @copy="onCopy"
    @cut="onCut"
    @dragstart.prevent
  />
</template>
