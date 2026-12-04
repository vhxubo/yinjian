<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { useNote } from '../composables/useNote'
import { copyRealText, sliceBySelection } from '../lib/clipboard'

const { realText, displayText, focusToken } = useNote()

const input = ref<HTMLTextAreaElement | null>(null)
const decoy = ref<HTMLDivElement | null>(null)
const composing = ref(false)

function focus(): void {
  input.value?.focus()
}

watch(focusToken, focus)
onMounted(focus)

function syncScroll(): void {
  if (!input.value || !decoy.value) return
  decoy.value.scrollTop = input.value.scrollTop
  decoy.value.scrollLeft = input.value.scrollLeft
}

function onInput(event: Event): void {
  const inputEvent = event as InputEvent
  if (composing.value || inputEvent.isComposing) return
  realText.value = (event.target as HTMLTextAreaElement).value
}

function onCompositionStart(): void {
  composing.value = true
}

function onCompositionEnd(event: Event): void {
  composing.value = false
  // 合成结束后的 value 已是最终原文，直接提交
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
    <!-- 下层：按原文长度生成的伪装文案，仅用于显示 -->
    <div ref="decoy" class="editor-layer mimic-layer absolute inset-0" aria-hidden="true">{{ displayText }}</div>

    <!-- 上层：持有真实文本的透明输入框，负责光标、输入与选区 -->
    <textarea
      ref="input"
      class="editor-layer stealth-input absolute inset-0 z-10"
      :value="realText"
      spellcheck="false"
      autocomplete="off"
      autocapitalize="off"
      autocorrect="off"
      aria-label="伪装输入区，复制时输出原文"
      @input="onInput"
      @compositionstart="onCompositionStart"
      @compositionend="onCompositionEnd"
      @scroll="syncScroll"
      @copy="onCopy"
      @cut="onCut"
      @dragstart.prevent
    />
  </div>
</template>
