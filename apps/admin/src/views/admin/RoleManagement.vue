<script setup lang="ts">
/**
 * 角色权限管理（super_admin）：角色模板 CRUD + 权限矩阵勾选。
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import {
  Shield,
  Plus,
  Lock,
  Trash2,
  ChevronDown,
  Check,
} from 'lucide-vue-next'
import {
  CheckboxRoot,
  CheckboxIndicator,
  CollapsibleRoot,
  CollapsibleTrigger,
  CollapsibleContent,
} from 'reka-ui'
import {
  UiButton,
  UiDialog,
  UiInput,
  UiTextarea,
  toast,
  confirmDialog,
} from '@/ui'
import {
  createRoleDefinition,
  deleteRoleDefinition,
  listRoleDefinitions,
  updateRoleDefinition,
  PERMISSION_GROUPS,
  PERMISSION_LABELS,
  type RoleDefinition,
} from '@/api/roles'

// ── 状态 ──
const roles = ref<RoleDefinition[]>([])
const loading = ref(false)
const selectedId = ref<number | null>(null)

const selected = computed(() =>
  roles.value.find((r) => r.id === selectedId.value) ?? null,
)

// 权限编辑快照（勾选后立刻写入此 Set，debounce 持久化到后端）
const dirtyPerms = ref<Set<string>>(new Set())

// 用于权限搜索过滤
const permFilter = ref('')

// 折叠面板状态：group key → 是否展开
const openGroups = ref<Record<string, boolean>>({})

// 持久化中标记
const saving = ref(false)

// debounce timer
let saveTimer: ReturnType<typeof setTimeout> | null = null

// ── 加载 ──
async function load() {
  loading.value = true
  try {
    roles.value = await listRoleDefinitions()
  } finally {
    loading.value = false
  }
}

// ── 选中角色 ──
function selectRole(role: RoleDefinition) {
  selectedId.value = role.id
  dirtyPerms.value = new Set(role.permissions)
  permFilter.value = ''
  // 默认全部展开
  openGroups.value = {}
  for (const g of PERMISSION_GROUPS) {
    openGroups.value[g.key] = true
  }
}

// ── 权限勾选 ──
function hasPerm(key: string): boolean {
  return dirtyPerms.value.has(key)
}

function togglePerm(key: string) {
  if (dirtyPerms.value.has(key)) {
    dirtyPerms.value.delete(key)
  } else {
    dirtyPerms.value.add(key)
  }
  // 触发新 reactive 引用以驱动 computed
  dirtyPerms.value = new Set(dirtyPerms.value)
  debounceSave()
}

function groupToggleAll(groupKey: string, perms: string[]) {
  const allOn = perms.every((p) => dirtyPerms.value.has(p))
  if (allOn) {
    for (const p of perms) dirtyPerms.value.delete(p)
  } else {
    for (const p of perms) dirtyPerms.value.add(p)
  }
  dirtyPerms.value = new Set(dirtyPerms.value)
  debounceSave()
}

function groupState(groupKey: string, perms: string[]): 'all' | 'some' | 'none' {
  const on = perms.filter((p) => dirtyPerms.value.has(p)).length
  if (on === 0) return 'none'
  if (on === perms.length) return 'all'
  return 'some'
}

function debounceSave() {
  if (saveTimer) clearTimeout(saveTimer)
  saveTimer = setTimeout(() => persistPerms(), 600)
}

async function persistPerms() {
  const role = selected.value
  if (!role) return
  saving.value = true
  try {
    const perms = [...dirtyPerms.value]
    await updateRoleDefinition(role.id, { permissions: perms })
    // 更新本地缓存
    const idx = roles.value.findIndex((r) => r.id === role.id)
    if (idx >= 0) {
      roles.value[idx] = { ...roles.value[idx], permissions: perms }
    }
  } catch {
    toast.error('保存权限失败')
  } finally {
    saving.value = false
  }
}

// 离开前确保最后一次保存
onBeforeUnmount(() => {
  if (saveTimer) {
    clearTimeout(saveTimer)
    persistPerms()
  }
})

// ── 新建角色 ──
const createOpen = ref(false)
const createSubmitting = ref(false)
const createForm = ref({ name: '', description: '' })

function openCreate() {
  createForm.value = { name: '', description: '' }
  createOpen.value = true
}

async function onSubmitCreate() {
  const f = createForm.value
  if (!f.name.trim()) {
    toast.warning('请填写角色名称')
    return
  }
  createSubmitting.value = true
  try {
    const created = await createRoleDefinition({
      name: f.name.trim(),
      description: f.description.trim() || undefined,
      permissions: [],
    })
    createOpen.value = false
    toast.success('角色已创建')
    await load()
    // 自动选中新建角色
    await nextTick()
    const found = roles.value.find((r) => r.name === created.name)
    if (found) selectRole(found)
  } finally {
    createSubmitting.value = false
  }
}

// ── 删除角色 ──
async function onDelete(role: RoleDefinition) {
  if (role.is_default) return
  const ok = await confirmDialog({
    title: '删除角色',
    message: `确定删除角色「${role.name}」？已分配该角色的成员将失去对应权限。`,
    confirmText: '删除',
  })
  if (!ok) return
  try {
    await deleteRoleDefinition(role.id)
    if (selectedId.value === role.id) {
      selectedId.value = null
      dirtyPerms.value = new Set()
    }
    toast.success('角色已删除')
    await load()
  } catch {
    toast.error('删除失败')
  }
}

// ── 权限过滤 ──
const filteredGroups = computed(() => {
  const q = permFilter.value.trim().toLowerCase()
  if (!q) return PERMISSION_GROUPS
  return PERMISSION_GROUPS
    .map((g) => ({
      ...g,
      perms: g.perms.filter(
        (p) =>
          p.toLowerCase().includes(q) ||
          (PERMISSION_LABELS[p] ?? p).toLowerCase().includes(q),
      ),
    }))
    .filter((g) => g.perms.length > 0)
})

onMounted(load)
</script>

<template>
  <div class="mx-auto max-w-5xl p-6 space-y-5">
    <!-- 页头 -->
    <header class="flex items-center justify-between">
      <div class="flex items-center gap-2">
        <Shield :size="20" class="text-[var(--color-primary)]" />
        <div>
          <h1 class="text-lg font-semibold text-[var(--color-text)]">角色权限</h1>
          <p class="text-xs text-[var(--color-text-faint)]">
            定义组织角色模板，控制每个角色在各模块中的操作权限
          </p>
        </div>
      </div>
    </header>

    <!-- 主体：左角色列表 + 右权限矩阵 -->
    <div class="flex gap-5 min-h-0">
      <!-- 左侧：角色列表 -->
      <div class="w-[260px] shrink-0 space-y-3">
        <div class="flex items-center justify-between">
          <span class="text-xs text-[var(--color-text-faint)]">
            {{ roles.length }} 个角色
          </span>
          <UiButton size="sm" variant="primary" @click="openCreate">
            <Plus :size="14" /> 新建角色
          </UiButton>
        </div>

        <div v-if="loading" class="text-sm text-[var(--color-text-faint)]">
          加载中…
        </div>

        <div v-else class="space-y-1.5">
          <button
            v-for="role in roles"
            :key="role.id"
            type="button"
            class="w-full text-left px-3.5 py-3 rounded-lg cursor-pointer transition-colors border"
            :class="
              selectedId === role.id
                ? 'bg-[var(--color-primary-soft)] border-[var(--color-primary)]'
                : 'bg-[var(--color-surface)] border-[var(--color-border)] hover:bg-[var(--color-surface-soft)]'
            "
            @click="selectRole(role)"
          >
            <div class="flex items-center justify-between gap-2">
              <span
                class="text-sm font-medium truncate"
                :class="
                  selectedId === role.id
                    ? 'text-[var(--color-primary)]'
                    : 'text-[var(--color-text)]'
                "
              >
                {{ role.name }}
              </span>
              <div class="flex items-center gap-1 shrink-0">
                <Lock
                  v-if="role.is_default"
                  :size="12"
                  class="text-[var(--color-text-faint)]"
                  title="系统默认角色"
                />
                <button
                  v-if="!role.is_default"
                  type="button"
                  class="p-0.5 rounded text-[var(--color-text-faint)] hover:text-[var(--color-danger)] transition-colors"
                  title="删除角色"
                  @click.stop="onDelete(role)"
                >
                  <Trash2 :size="13" />
                </button>
              </div>
            </div>
            <div
              v-if="role.description"
              class="text-[11px] text-[var(--color-text-faint)] mt-0.5 truncate"
            >
              {{ role.description }}
            </div>
            <div class="text-[11px] text-[var(--color-text-muted)] mt-1">
              {{ role.permissions.length }} 项权限
            </div>
          </button>

          <div
            v-if="roles.length === 0"
            class="text-sm text-[var(--color-text-faint)] text-center py-8"
          >
            暂无角色
          </div>
        </div>
      </div>

      <!-- 右侧：权限矩阵 -->
      <div class="flex-1 min-w-0">
        <!-- 未选中提示 -->
        <div
          v-if="!selected"
          class="flex items-center justify-center h-64 text-sm text-[var(--color-text-faint)] bg-[var(--color-surface)] rounded-xl border border-[var(--color-border)]"
        >
          请从左侧选择一个角色以编辑其权限
        </div>

        <!-- 权限编辑区 -->
        <div
          v-else
          class="bg-[var(--color-surface)] rounded-xl border border-[var(--color-border)] p-5 space-y-4"
        >
          <!-- 角色信息 + 操作 -->
          <div class="flex items-start justify-between">
            <div>
              <div class="flex items-center gap-2">
                <h2 class="text-base font-semibold text-[var(--color-text)]">
                  {{ selected.name }}
                </h2>
                <Lock
                  v-if="selected.is_default"
                  :size="13"
                  class="text-[var(--color-text-faint)]"
                  title="系统默认角色"
                />
              </div>
              <p
                v-if="selected.description"
                class="text-xs text-[var(--color-text-faint)] mt-0.5"
              >
                {{ selected.description }}
              </p>
            </div>
            <span
              v-if="saving"
              class="text-xs text-[var(--color-text-faint)] animate-pulse"
            >
              保存中…
            </span>
            <span v-else class="text-xs text-[var(--color-text-faint)]">
              已选 {{ dirtyPerms.size }} / 41 项权限
            </span>
          </div>

          <!-- 权限搜索 -->
          <div class="w-full max-w-xs">
            <UiInput
              v-model="permFilter"
              placeholder="搜索权限点…"
            />
          </div>

          <!-- 权限分组 -->
          <div class="space-y-2 max-h-[60vh] overflow-y-auto pr-1">
            <div
              v-for="group in filteredGroups"
              :key="group.key"
              class="rounded-lg border border-[var(--color-border)] bg-[var(--color-bg)]"
            >
              <CollapsibleRoot
                :open="openGroups[group.key] ?? true"
                @update:open="openGroups[group.key] = $event"
              >
                <CollapsibleTrigger
                  class="w-full flex items-center justify-between px-3.5 py-2.5 cursor-pointer rounded-t-lg transition-colors hover:bg-[var(--color-surface-soft)]"
                  :class="
                    (openGroups[group.key] ?? true)
                      ? ''
                      : 'rounded-b-lg'
                  "
                >
                  <div class="flex items-center gap-2.5">
                    <ChevronDown
                      :size="14"
                      class="text-[var(--color-text-muted)] transition-transform"
                      :class="
                        (openGroups[group.key] ?? true)
                          ? 'rotate-0'
                          : '-rotate-90'
                      "
                    />
                    <span class="text-sm font-medium text-[var(--color-text)]">
                      {{ group.label }}
                    </span>
                    <span class="text-[11px] text-[var(--color-text-faint)]">
                      {{ groupState(group.key, group.perms) === 'all' ? '全部' : groupState(group.key, group.perms) === 'some' ? '部分' : '无' }}
                    </span>
                  </div>
                  <button
                    type="button"
                    class="text-[11px] text-[var(--color-primary)] hover:underline shrink-0"
                    @click.stop="groupToggleAll(group.key, group.perms)"
                  >
                    {{
                      groupState(group.key, group.perms) === 'all'
                        ? '全部取消'
                        : '全选'
                    }}
                  </button>
                </CollapsibleTrigger>

                <CollapsibleContent>
                  <div
                    class="grid grid-cols-2 gap-x-4 gap-y-1 px-3.5 pb-3 pt-1 border-t border-[var(--color-border)]"
                  >
                    <label
                      v-for="perm in group.perms"
                      :key="perm"
                      class="flex items-center gap-2 py-1.5 cursor-pointer rounded text-sm transition-colors hover:text-[var(--color-text)]"
                      :class="
                        hasPerm(perm)
                          ? 'text-[var(--color-text)]'
                          : 'text-[var(--color-text-muted)]'
                      "
                    >
                      <CheckboxRoot
                        :checked="hasPerm(perm)"
                        :disabled="saving"
                        class="flex items-center justify-center w-4 h-4 rounded-[3px] border shrink-0 transition-colors"
                        :class="
                          hasPerm(perm)
                            ? 'bg-[var(--color-primary)] border-[var(--color-primary)]'
                            : 'bg-transparent border-[var(--color-border)] hover:border-[var(--color-primary)]'
                        "
                        @update:checked="togglePerm(perm)"
                      >
                        <CheckboxIndicator>
                          <Check
                            :size="12"
                            class="text-white"
                            v-if="hasPerm(perm)"
                          />
                        </CheckboxIndicator>
                      </CheckboxRoot>
                      <span class="text-[13px]">
                        {{ PERMISSION_LABELS[perm] ?? perm }}
                      </span>
                    </label>
                  </div>
                </CollapsibleContent>
              </CollapsibleRoot>
            </div>

            <div
              v-if="filteredGroups.length === 0"
              class="text-sm text-[var(--color-text-faint)] text-center py-8"
            >
              没有匹配的权限点
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- 新建角色 Dialog -->
    <UiDialog v-model:open="createOpen" title="新建角色">
      <div class="space-y-3">
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">
            角色名称
          </label>
          <UiInput
            v-model="createForm.name"
            placeholder="例如：设计师、运维"
          />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">
            描述（选填）
          </label>
          <UiTextarea
            v-model="createForm.description"
            placeholder="简要说明该角色的职责范围"
            :rows="3"
          />
        </div>
        <div class="flex justify-end gap-2 pt-2">
          <UiButton variant="secondary" @click="createOpen = false">
            取消
          </UiButton>
          <UiButton
            variant="primary"
            :loading="createSubmitting"
            @click="onSubmitCreate"
          >
            创建
          </UiButton>
        </div>
      </div>
    </UiDialog>
  </div>
</template>
