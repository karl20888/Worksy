<script setup lang="ts">
import { computed } from 'vue'
import MarkdownIt from 'markdown-it'

const props = defineProps<{ content: string }>()

const md = new MarkdownIt({ breaks: true, linkify: true })

const html = computed(() => {
  if (!props.content) return ''
  try {
    return md.render(props.content)
  } catch {
    return props.content.replace(/</g, '&lt;')
  }
})
</script>

<template>
  <div v-if="content" class="md-body" v-html="html" />
</template>

<style scoped>
.md-body :deep(p) {
  margin: 0.5em 0;
}
.md-body :deep(p:first-child) {
  margin-top: 0;
}
.md-body :deep(p:last-child) {
  margin-bottom: 0;
}
.md-body :deep(h1),
.md-body :deep(h2),
.md-body :deep(h3),
.md-body :deep(h4) {
  margin: 0.8em 0 0.4em;
  font-weight: 600;
  line-height: 1.3;
}
.md-body :deep(h1) { font-size: 1.25em; }
.md-body :deep(h2) { font-size: 1.15em; }
.md-body :deep(h3) { font-size: 1.05em; }
.md-body :deep(ul),
.md-body :deep(ol) {
  margin: 0.4em 0;
  padding-left: 1.5em;
}
.md-body :deep(li) {
  margin: 0.15em 0;
}
.md-body :deep(code) {
  background: rgba(127, 127, 127, 0.15);
  padding: 0.15em 0.35em;
  border-radius: 3px;
  font-size: 0.9em;
  font-family: 'Menlo', 'Consolas', monospace;
}
.md-body :deep(pre) {
  margin: 0.5em 0;
  padding: 0.75em 1em;
  border-radius: 6px;
  background: rgba(0, 0, 0, 0.06);
  overflow-x: auto;
}
.md-body :deep(pre code) {
  background: none;
  padding: 0;
  font-size: 0.85em;
}
.md-body :deep(blockquote) {
  margin: 0.5em 0;
  padding-left: 0.75em;
  border-left: 3px solid rgba(127, 127, 127, 0.3);
  color: var(--color-muted-foreground, #666);
}
.md-body :deep(a) {
  color: var(--color-primary, #3b6fe0);
  text-decoration: underline;
}
.md-body :deep(hr) {
  margin: 0.8em 0;
  border: none;
  border-top: 1px solid rgba(127, 127, 127, 0.2);
}
.md-body :deep(table) {
  border-collapse: collapse;
  margin: 0.5em 0;
  width: 100%;
}
.md-body :deep(th),
.md-body :deep(td) {
  border: 1px solid rgba(127, 127, 127, 0.2);
  padding: 0.35em 0.6em;
  text-align: left;
}
.md-body :deep(th) {
  background: rgba(127, 127, 127, 0.08);
  font-weight: 600;
}
.md-body :deep(strong) {
  font-weight: 600;
}
</style>
