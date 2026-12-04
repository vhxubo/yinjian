<script setup lang="ts">
import { nextTick, onMounted, ref, watch } from 'vue'
import { useNote } from '../composables/useNote'

const { realText, revealing, revealHold } = useNote()

const BASE_FONT = 14
const MIN_FONT = 8

const body = ref<HTMLDivElement | null>(null)
const fontSize = ref(BASE_FONT)
/** 字号压到下限仍放不下时，改为可滚动查看 */
const scrollable = ref(false)

/**
 * 让整篇原文一屏放下：按比例估算字号后逐档微调。
 * 极长文本缩到下限仍放不下时，退回可滚动模式，保证“全部文本”都能看到。
 */
async function fitToViewport(): Promise<void> {
  if (!revealing.value) return
  fontSize.value = BASE_FONT
  scrollable.value = false
  await nextTick()
  const element = body.value
  if (!element || !revealing.value) return

  let size = BASE_FONT
  for (let step = 0; step < 14; step += 1) {
    if (!revealing.value) return
    const overflow = element.scrollHeight - element.clientHeight
    if (overflow <= 1 || size <= MIN_FONT) break
    // 宽度不变时行数只跟字号相关，按高度比例直接收敛，再补一档微调
    const ratio = element.clientHeight / Math.max(element.scrollHeight, 1)
    const next = Math.max(MIN_FONT, Math.min(size - 0.5, size * ratio))
    size = Math.round(next * 2) / 2
    fontSize.value = size
    await nextTick()
  }
  scrollable.value = element.scrollHeight > element.clientHeight + 1
}

watch(
  [revealing, realText],
  ([active]) => {
    if (!active) {
      // 松开即隐藏：直接复位字号，下次显示重新适配
      fontSize.value = BASE_FONT
      scrollable.value = false
      return
    }
    void fitToViewport()
  },
  { flush: 'post' },
)

// 挂载时已在查看状态（例如窗口刚显示）也要适配一次
onMounted(() => {
  if (revealing.value) void fitToViewport()
})
</script>

<template>
  <div
    v-if="revealing"
    class="reveal-overlay absolute inset-0 z-40 select-none"
    aria-live="polite"
    :aria-label="revealHold ? '原文查看中，松开快捷键隐藏' : '原文查看中'"
  >
    <div
      ref="body"
      class="reveal-body"
      :class="{ 'reveal-body-scroll': scrollable }"
      :style="{ fontSize: `${fontSize}px` }"
    >{{ realText || '（暂无内容）' }}</div>
    <span class="reveal-hint">
      {{ scrollable ? '可滚动 · 松开隐藏' : revealHold ? '松开立即隐藏' : '稍后自动隐藏' }}
    </span>
  </div>
</template>
