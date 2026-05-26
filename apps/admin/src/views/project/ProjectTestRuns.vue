<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Loader2, RefreshCw, Bug, ExternalLink } from 'lucide-vue-next'
import { toast, UiButton, UiSelect, type SelectOption } from '@/ui'
import {
  listProjectTestRuns,
  createBugFromRun,
  RUN_RESULT_META,
  type TestRun,
  type RunResult,
} from '@/api/testRuns'
import { listIterations, type Iteration } from '@/api/iterations'
import { listTestCases, type TestCase } from '@/api/testCases'

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.id))

const runs = ref<TestRun[]>([])
const iterations = ref<Iteration[]>([])
const testCases = ref<Map<number, TestCase>>(new Map())
const loading = ref(false)
const filter = reactive({ iteration_id: '' as string | '', result: '' as RunResult | '' })

async function refresh() {
  loading.value = true
  try {
    const query: Parameters<typeof listProjectTestRuns>[1] = {}
    if (filter.iteration_id) query.iteration_id = Number(filter.iteration_id)
    if (filter.result) query.result = filter.result as RunResult
    runs.value = await listProjectTestRuns(projectId.value, query)

    // Lazy-load test_cases for unique IDs in this batch (one-shot)
    const tcIds = Array.from(new Set(runs.value.map((r) => r.test_case_id)))
    const missing = tcIds.filter((id) => !testCases.value.has(id))
    if (missing.length > 0) {
      const all = await listTestCases(projectId.value, {})
      const map = new Map(testCases.value)
      all.forEach((tc) => map.set(tc.id, tc))
      testCases.value = map
    }
  } finally {
    loading.value = false
  }
}

onMounted(async () => {
  iterations.value = await listIterations(projectId.value)
  await refresh()
})

const iterationOptions = computed<SelectOption[]>(() => [
  { value: '', label: '全部迭代' },
  ...iterations.value.map((it) => ({ value: String(it.id), label: it.name })),
])

const resultOptions: SelectOption[] = [
  { value: '', label: '全部结果' },
  { value: 'pass', label: '通过' },
  { value: 'fail', label: '失败' },
  { value: 'blocked', label: '阻塞' },
  { value: 'skip', label: '跳过' },
]

function tcKey(r: TestRun): string {
  return testCases.value.get(r.test_case_id)?.key ?? `#${r.test_case_id}`
}
function tcTitle(r: TestRun): string {
  return testCases.value.get(r.test_case_id)?.title ?? '(用例已删)'
}

function gotoTestCase(r: TestRun) {
  router.push({
    name: 'project-test-case-detail',
    params: { id: projectId.value, tcId: r.test_case_id },
  })
}

async function onCreateBug(run: TestRun) {
  try {
    const result = await createBugFromRun(run.id, {})
    toast.success(`已创建 Bug ${result.bug_key}`)
    refresh()
  } catch (e: unknown) {
    toast.error(`创建失败: ${(e as Error).message}`)
  }
}

function gotoBug(bugId: number) {
  router.push({ name: 'work-item-page', params: { id: bugId } })
}

function iterationLabel(itId: number | null): string {
  if (!itId) return '(无迭代)'
  return iterations.value.find((it) => it.id === itId)?.name ?? `#${itId}`
}
</script>

<template>
  <div class="p-6 space-y-4">
    <!-- Toolbar -->
    <div class="flex items-center gap-2 flex-wrap">
      <UiSelect
        v-model="filter.iteration_id"
        :options="iterationOptions"
        placeholder="迭代"
        @update:model-value="refresh"
      />
      <UiSelect
        v-model="filter.result"
        :options="resultOptions"
        placeholder="结果"
        @update:model-value="refresh"
      />
      <div class="flex-1" />
      <UiButton variant="ghost" size="sm" :loading="loading" @click="refresh">
        <RefreshCw :size="14" /> 刷新
      </UiButton>
    </div>

    <!-- Body -->
    <div
      class="bg-[var(--color-surface)] rounded-lg border border-[var(--color-border)] overflow-hidden"
    >
      <table class="w-full text-sm">
        <thead class="bg-[var(--color-surface-soft)] text-xs text-[var(--color-text-muted)]">
          <tr>
            <th class="text-left p-3 w-20">结果</th>
            <th class="text-left p-3">用例</th>
            <th class="text-left p-3 w-32">执行人</th>
            <th class="text-left p-3 w-32">时间</th>
            <th class="text-left p-3 w-24">迭代</th>
            <th class="text-left p-3 w-32">备注</th>
            <th class="text-right p-3 w-28">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-if="loading && runs.length === 0">
            <td colspan="7" class="p-12 text-center text-[var(--color-text-faint)]">
              <Loader2 class="inline-block animate-spin" :size="16" /> 加载中…
            </td>
          </tr>
          <tr v-else-if="runs.length === 0">
            <td colspan="7" class="p-12 text-center text-[var(--color-text-faint)]">暂无 run</td>
          </tr>
          <tr
            v-for="r in runs"
            :key="r.id"
            class="border-t border-[var(--color-border)]"
          >
            <td class="p-3">
              <span
                class="inline-block px-2 py-0.5 rounded text-xs"
                :class="RUN_RESULT_META[r.result].color"
              >
                {{ RUN_RESULT_META[r.result].label }}
              </span>
            </td>
            <td
              class="p-3 cursor-pointer hover:text-[var(--color-primary)]"
              @click="gotoTestCase(r)"
            >
              <span class="font-mono text-xs">{{ tcKey(r) }}</span>
              <span class="ml-2">{{ tcTitle(r) }}</span>
            </td>
            <td class="p-3 text-[var(--color-text-muted)] text-xs">#{{ r.runner_id }}</td>
            <td class="p-3 text-[var(--color-text-muted)] text-xs">
              {{ new Date(r.executed_at).toLocaleString('zh-CN') }}
            </td>
            <td class="p-3 text-[var(--color-text-muted)] text-xs">
              {{ iterationLabel(r.iteration_id) }}
            </td>
            <td class="p-3 text-[var(--color-text-muted)] text-xs max-w-[12rem] truncate">
              {{ r.note ?? '—' }}
            </td>
            <td class="p-3 text-right">
              <UiButton
                v-if="r.result === 'fail' && !r.bug_id"
                size="sm"
                variant="primary"
                @click="onCreateBug(r)"
              >
                <Bug :size="12" /> 创 Bug
              </UiButton>
              <UiButton
                v-else-if="r.bug_id"
                size="sm"
                variant="ghost"
                @click="gotoBug(r.bug_id)"
              >
                <ExternalLink :size="12" /> Bug #{{ r.bug_id }}
              </UiButton>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>
</template>
