<script setup lang="ts">
import { computed } from 'vue'

type ArtType = 'box' | 'search' | 'chart' | 'inbox'

const props = withDefaults(defineProps<{
  type?: ArtType
  size?: number
  title?: string
  hint?: string
}>(), {
  type: 'box',
  size: 120,
})

const sizePx = computed(() => `${props.size}px`)
</script>

<template>
  <div class="empty-art">
    <svg
      :width="sizePx" :height="sizePx" viewBox="0 0 120 120"
      fill="none" xmlns="http://www.w3.org/2000/svg"
    >
      <!-- box: 空箱子 -->
      <g v-if="type === 'box'">
        <ellipse cx="60" cy="100" rx="42" ry="6" fill="var(--worksy-border)" opacity="0.4"/>
        <path d="M28 56 L60 42 L92 56 L60 70 Z" fill="var(--worksy-primary)" opacity="0.18"/>
        <path d="M28 56 L28 88 L60 102 L60 70 Z" fill="var(--worksy-primary)" opacity="0.30"/>
        <path d="M92 56 L92 88 L60 102 L60 70 Z" fill="var(--worksy-primary)" opacity="0.45"/>
        <path d="M28 56 L60 42 L92 56" stroke="var(--worksy-primary)" stroke-width="2" stroke-linejoin="round"/>
        <path d="M60 70 L60 102" stroke="var(--worksy-primary)" stroke-width="1.5" opacity="0.4"/>
        <circle cx="48" cy="30" r="3" fill="var(--worksy-warning)" opacity="0.7"/>
        <circle cx="84" cy="34" r="2.5" fill="var(--worksy-success)" opacity="0.7"/>
        <circle cx="72" cy="22" r="2" fill="var(--worksy-primary)" opacity="0.6"/>
      </g>

      <!-- search: 放大镜 + 文档 -->
      <g v-else-if="type === 'search'">
        <ellipse cx="60" cy="102" rx="38" ry="5" fill="var(--worksy-border)" opacity="0.4"/>
        <rect x="34" y="28" width="44" height="56" rx="4"
              fill="var(--worksy-surface)" stroke="var(--worksy-primary)" stroke-width="2" opacity="0.7"/>
        <line x1="42" y1="40" x2="68" y2="40" stroke="var(--worksy-primary)" stroke-width="1.5" opacity="0.5"/>
        <line x1="42" y1="50" x2="60" y2="50" stroke="var(--worksy-primary)" stroke-width="1.5" opacity="0.5"/>
        <line x1="42" y1="60" x2="64" y2="60" stroke="var(--worksy-primary)" stroke-width="1.5" opacity="0.5"/>
        <circle cx="76" cy="76" r="14" fill="none" stroke="var(--worksy-warning)" stroke-width="3"/>
        <line x1="86" y1="86" x2="98" y2="98" stroke="var(--worksy-warning)" stroke-width="4" stroke-linecap="round"/>
      </g>

      <!-- chart: 折线图 -->
      <g v-else-if="type === 'chart'">
        <ellipse cx="60" cy="102" rx="40" ry="5" fill="var(--worksy-border)" opacity="0.4"/>
        <rect x="22" y="26" width="76" height="64" rx="4"
              fill="var(--worksy-surface)" stroke="var(--worksy-border-strong)" stroke-width="1.5"/>
        <line x1="30" y1="80" x2="92" y2="80" stroke="var(--worksy-border)" stroke-width="1"/>
        <line x1="30" y1="64" x2="92" y2="64" stroke="var(--worksy-border)" stroke-width="1" stroke-dasharray="3"/>
        <line x1="30" y1="48" x2="92" y2="48" stroke="var(--worksy-border)" stroke-width="1" stroke-dasharray="3"/>
        <polyline points="30,72 44,58 56,66 70,42 86,52"
                  fill="none" stroke="var(--worksy-primary)" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>
        <circle cx="30" cy="72" r="3" fill="var(--worksy-primary)"/>
        <circle cx="44" cy="58" r="3" fill="var(--worksy-primary)"/>
        <circle cx="56" cy="66" r="3" fill="var(--worksy-primary)"/>
        <circle cx="70" cy="42" r="3" fill="var(--worksy-primary)"/>
        <circle cx="86" cy="52" r="3" fill="var(--worksy-primary)"/>
      </g>

      <!-- inbox: 信封 -->
      <g v-else-if="type === 'inbox'">
        <ellipse cx="60" cy="100" rx="42" ry="5" fill="var(--worksy-border)" opacity="0.4"/>
        <rect x="22" y="42" width="76" height="52" rx="6" fill="var(--worksy-primary)" opacity="0.18"/>
        <path d="M22 50 L60 76 L98 50" stroke="var(--worksy-primary)" stroke-width="2" fill="none" stroke-linejoin="round"/>
        <rect x="22" y="42" width="76" height="52" rx="6" stroke="var(--worksy-primary)" stroke-width="2" fill="none"/>
        <circle cx="92" cy="36" r="14" fill="var(--worksy-danger)"/>
        <text x="92" y="40" text-anchor="middle" fill="#fff" font-size="11" font-weight="700">0</text>
      </g>
    </svg>

    <div v-if="title" class="art-title">{{ title }}</div>
    <div v-if="hint" class="art-hint text-muted">{{ hint }}</div>
    <div class="art-slot">
      <slot />
    </div>
  </div>
</template>

<style scoped>
.empty-art {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 24px 16px;
  color: var(--worksy-text-muted);
}
.art-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--worksy-text-soft);
  margin-top: 4px;
}
.art-hint {
  font-size: 13px;
  text-align: center;
}
.art-slot {
  margin-top: 8px;
}
</style>
