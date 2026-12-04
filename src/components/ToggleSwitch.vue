<script setup lang="ts">
const props = defineProps<{ modelValue: boolean; label: string }>()
const emit = defineEmits<{ 'update:modelValue': [boolean] }>()
</script>

<template>
  <button
    type="button"
    role="switch"
    :aria-checked="props.modelValue"
    :aria-label="props.label"
    class="relative h-4 w-7 shrink-0 rounded-full transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-400/60"
    :class="props.modelValue ? 'bg-blue-600' : 'bg-slate-300 dark:bg-slate-600'"
    @click="emit('update:modelValue', !props.modelValue)"
  >
    <span
      class="absolute top-0.5 h-3 w-3 rounded-full bg-white shadow-sm transition-all"
      :class="props.modelValue ? 'left-3.5' : 'left-0.5'"
    />
  </button>
</template>
