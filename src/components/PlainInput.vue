<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { useNote } from '../composables/useNote'
import { copyRealText, sliceBySelection } from '../lib/clipboard'

const { realText, focusToken } = useNote()
const input = ref<HTMLTextAreaElement | null>(null)
const composing = ref(false)

function focus(): void {
  input.value?.focus()
}

watch(focusToken, focus)
onMounted(focus)

function onInput(event: Event): void {
  const inputEvent = event as InputEvent
  // 输入法组合期间的临时文本不写状态，compositionend 后再提交最终值
  if (composing.value || inputEvent.isComposing) return
  realText.value = (event.target as HTMLTextAreaElement).value
}

function onCompositionStart(): void {
  composing.value = true
}

function onCompositionEnd(event: Event): void {
  composing.value = false
  realText.value = (event.target as HTMLTextAreaElement).value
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
  <div class="absolute inset-0">
    <textarea
      ref="input"
      class="editor-layer plain-layer absolute inset-0 z-10"
      :value="realText"
      placeholder="随便写点什么，退出后会自动恢复…"
      spellcheck="false"
      autocomplete="off"
      autocapitalize="off"
      autocorrect="off"
      aria-label="普通输入区"
      @input="onInput"
      @compositionstart="onCompositionStart"
      @compositionend="onCompositionEnd"
      @copy="onCopy"
      @cut="onCut"
    />
  </div>
</template>
