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
  const element = event.target as HTMLTextAreaElement
  // 输入法组合过程中的临时文本不写入状态，compositionend 后的最终 input 才提交
  const inputEvent = event as InputEvent
  if (composing.value || inputEvent.isComposing) return
  realText.value = element.value
}

function onCompositionStart(): void {
  composing.value = true
}

/**
 * 组合结束必须自己提交一次：Chromium/WebView2 上屏时只发一个 isComposing=true 的
 * input 事件，compositionend 之后不再补发 input。少了这一步，最后一个上屏的词要等
 * 下一次按键才落进状态（盲打看不见，切 tab 直接丢），字数和落盘都滞后。
 */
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
    @compositionstart="onCompositionStart"
    @compositionend="onCompositionEnd"
    @copy="onCopy"
    @cut="onCut"
    @dragstart.prevent
  />
</template>
