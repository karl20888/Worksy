<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { toast, confirmDialog } from '@/ui'
import { Loader2, Plus, X, AlertTriangle, ChevronDown, ChevronUp } from 'lucide-vue-next'
import { useProjectStore } from '@/stores/project'
import {
  updateProject,
  deleteProject,
  getProjectRoleOverrides,
  upsertProjectRoleOverride,
  deleteProjectRoleOverride,
  type WipLimits,
  type ProjectRoleOverride,
} from '@/api/projects'
import {
  listRoleDefinitions,
  PERMISSION_GROUPS,
  PERMISSION_LABELS,
  type RoleDefinition,
} from '@/api/roles'
import { UiButton, UiInput, UiTextarea, UiCard } from '@/ui'

const store = useProjectStore()
const saving = ref(false)

// ── 基本信息 ──
const projectName = ref('')
const projectDesc = ref('')
const savingBasic = ref(false)

// ── WIP / DoD ──
const dodItems = ref<string[]>([])
const wipLimits = ref<WipLimits>({})

const COLUMNS: Array<{ key: keyof WipLimits; label: string }> = [
  { key: 'backlog',   label: '待办（Backlog）' },
  { key: 'doing',     label: '进行中（Doing）' },
  { key: 'reviewing', label: '待评审（Reviewing）' },
  { key: 'done',      label: '已完成（Done）' },
]

function hydrate() {
  const p = store.current
  if (!p) return
  projectName.value = p.name
  projectDesc.value = p.description ?? ''
  dodItems.value = [...(p.dod_template ?? [])]
  wipLimits.value = { ...(p.wip_limits ?? {}) }
}

onMounted(() => {
  hydrate()
  if (store.canManage) loadRolesData()
})
watch(() => store.current?.id, () => {
  hydrate()
  if (store.canManage) loadRolesData()
})

// ── 基本信息保存 ──
async function saveBasic() {
  if (!store.current) return
  savingBasic.value = true
  try {
    const updated = await updateProject(store.current.id, {
      name: projectName.value.trim() || undefined,
      description: projectDesc.value.trim() || undefined,
    })
    store.current.name = updated.name
    store.current.description = updated.description
    toast.success('基本信息已保存')
  } finally {
    savingBasic.value = false
  }
}

// ── DoD 操作 ──
function addDodItem() {
  dodItems.value.push('')
}
function removeDodItem(i: number) {
  dodItems.value.splice(i, 1)
}

function applyDefaultDod() {
  dodItems.value = [
    '代码已合并到主干',
    '单元测试覆盖率 ≥ 80%',
    'Code Review 至少一人 Approve',
    '在测试环境部署并通过冒烟测试',
    'PO 在 Sprint Review 已点头验收',
    '相关接口文档已更新',
  ]
}

async function saveWipDod() {
  if (!store.current) return
  saving.value = true
  try {
    const cleanedDod = dodItems.value.map((s) => s.trim()).filter(Boolean)
    const cleanedWip: WipLimits = {}
    for (const { key } of COLUMNS) {
      const v = wipLimits.value[key]
      if (v != null && v > 0) cleanedWip[key] = v
    }
    const updated = await updateProject(store.current.id, {
      dod_template: cleanedDod,
      wip_limits: cleanedWip,
    })
    store.current.dod_template = updated.dod_template
    store.current.wip_limits = updated.wip_limits
    toast.success('WIP / DoD 已保存')
  } finally {
    saving.value = false
  }
}

// ── 角色权限 ──
const roleDefs = ref<RoleDefinition[]>([])
const overrides = ref<ProjectRoleOverride[]>([])
const rolesLoading = ref(false)
const expandedRoleId = ref<number | null>(null)
const editingOverride = ref<{ roleDefId: number; permissions: string[] } | null>(null)
const savingOverride = ref(false)

async function loadRolesData() {
  if (!store.current) return
  rolesLoading.value = true
  try {
    const [defs, ovs] = await Promise.all([
      listRoleDefinitions(),
      getProjectRoleOverrides(store.current.id).catch(() => [] as ProjectRoleOverride[]),
    ])
    roleDefs.value = defs
    overrides.value = ovs
  } finally {
    rolesLoading.value = false
  }
}

/** 判断角色定义是否有项目级覆盖 */
function hasOverride(roleDefId: number): boolean {
  return overrides.value.some((o) => o.role_definition_id === roleDefId)
}

/** 获取角色的覆盖条目 */
function getOverride(roleDefId: number): ProjectRoleOverride | undefined {
  return overrides.value.find((o) => o.role_definition_id === roleDefId)
}

/** 角色的有效权限（覆盖后的优先） */
function effectivePermissions(rd: RoleDefinition): string[] {
  const ov = getOverride(rd.id)
  if (ov?.overridden_permissions) return ov.overridden_permissions
  return rd.permissions
}

function toggleExpand(roleDefId: number) {
  expandedRoleId.value = expandedRoleId.value === roleDefId ? null : roleDefId
  editingOverride.value = null
}

function startEditOverride(rd: RoleDefinition) {
  const ov = getOverride(rd.id)
  editingOverride.value = {
    roleDefId: rd.id,
    permissions: [...(ov?.overridden_permissions ?? rd.permissions)],
  }
}

function cancelEditOverride() {
  editingOverride.value = null
}

function toggleOverridePerm(perm: string) {
  if (!editingOverride.value) return
  const idx = editingOverride.value.permissions.indexOf(perm)
  if (idx >= 0) {
    editingOverride.value.permissions.splice(idx, 1)
  } else {
    editingOverride.value.permissions.push(perm)
  }
}

async function saveOverride() {
  if (!store.current || !editingOverride.value) return
  savingOverride.value = true
  try {
    const { roleDefId, permissions } = editingOverride.value
    const result = await upsertProjectRoleOverride(store.current.id, roleDefId, permissions)
    // 更新本地 overrides 列表
    const idx = overrides.value.findIndex((o) => o.role_definition_id === roleDefId)
    if (idx >= 0) {
      overrides.value[idx] = result
    } else {
      overrides.value.push(result)
    }
    editingOverride.value = null
    toast.success('角色覆盖已保存')
  } finally {
    savingOverride.value = false
  }
}

async function resetOverride(roleDefId: number, roleName: string) {
  if (!store.current) return
  if (!(await confirmDialog({
    message: `确认将「${roleName}」重置为模板权限？`,
    type: 'danger',
  }))) return
  try {
    await deleteProjectRoleOverride(store.current.id, roleDefId)
    overrides.value = overrides.value.filter((o) => o.role_definition_id !== roleDefId)
    toast.success('已重置为模板')
  } catch {
    // 可能覆盖不存在
  }
}

// ── 危险操作 ──
const confirmingDelete = ref(false)
const deleting = ref(false)

async function archiveProject() {
  if (!store.current) return
  if (!(await confirmDialog({
    message: `确认归档项目「${store.current.name}」？归档后项目变为只读。`,
    type: 'danger',
  }))) return
  try {
    await updateProject(store.current.id, { status: 'archived' })
    store.current.status = 'archived'
    toast.success('项目已归档')
  } catch {
    // error handled by interceptor
  }
}

async function unarchiveProject() {
  if (!store.current) return
  try {
    await updateProject(store.current.id, { status: 'active' })
    store.current.status = 'active'
    toast.success('项目已激活')
  } catch {
    // error handled by interceptor
  }
}

async function doDeleteProject() {
  if (!store.current) return
  deleting.value = true
  try {
    await deleteProject(store.current.id)
    toast.success('项目已删除')
    store.leave()
  } finally {
    deleting.value = false
    confirmingDelete.value = false
  }
}

const canManage = computed(() => store.canManage)
const isOwner = computed(() => store.isOwner)
</script>

<template>
  <div class="flex flex-col gap-5 max-w-[820px]">
    <div
      v-if="!store.current"
      class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)]"
    >
      <Loader2 :size="14" class="animate-spin" />
      加载中…
    </div>

    <template v-else>
      <!-- ════════════════════════════════════════════ -->
      <!-- 第一段：基本信息 -->
      <!-- ════════════════════════════════════════════ -->
      <UiCard padding="lg">
        <div class="flex justify-between items-end mb-4">
          <div>
            <h3 class="m-0 text-lg font-bold text-[var(--color-text)]">基本信息</h3>
            <p class="m-0 text-[13px] text-[var(--color-text-muted)] mt-1">
              项目名称、描述和 Key。仅 Owner / PM 可编辑。
            </p>
          </div>
          <UiButton
            v-if="canManage"
            variant="primary"
            :loading="savingBasic"
            @click="saveBasic"
          >
            保存
          </UiButton>
        </div>

        <div class="flex flex-col gap-4">
          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              项目 Key
            </label>
            <input
              :value="store.current.key"
              disabled
              class="w-full h-9 px-3 text-sm rounded-md bg-[var(--color-surface-soft)] text-[var(--color-text-muted)]
                     border border-[var(--color-border)] outline-none cursor-not-allowed"
            />
            <p class="mt-1 text-[11px] text-[var(--color-text-faint)]">
              创建后不可修改，用于 Git 仓库前缀等场景
            </p>
          </div>

          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              项目名称
            </label>
            <UiInput
              v-model="projectName"
              :disabled="!canManage"
              placeholder="输入项目名称"
            />
          </div>

          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              项目描述
            </label>
            <UiTextarea
              v-model="projectDesc"
              :disabled="!canManage"
              placeholder="简要描述项目目标和范围"
              :rows="3"
            />
          </div>
        </div>
      </UiCard>

      <!-- WIP 限制 -->
      <UiCard padding="lg">
        <div class="flex justify-between items-end mb-4">
          <div>
            <h4 class="m-0 text-base font-semibold text-[var(--color-text)]">看板 WIP 限制</h4>
            <p class="m-0 text-[12px] text-[var(--color-text-muted)] mt-1">
              每列最多允许的工作项数，超限不会阻断但会标红提示。留空 = 不限。
            </p>
          </div>
          <UiButton
            v-if="canManage"
            variant="primary"
            :loading="saving"
            @click="saveWipDod"
          >
            保存 WIP / DoD
          </UiButton>
        </div>
        <div class="grid grid-cols-4 gap-3">
          <div v-for="col in COLUMNS" :key="col.key">
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              {{ col.label }}
            </label>
            <UiInput
              :model-value="wipLimits[col.key] == null ? '' : String(wipLimits[col.key])"
              type="number"
              :disabled="!canManage"
              placeholder="不限"
              @update:model-value="(v: string) => {
                if (v === '' || Number.isNaN(Number(v))) delete wipLimits[col.key]
                else wipLimits[col.key] = Number(v)
              }"
            />
          </div>
        </div>
        <p class="mt-3 text-[12px] text-[var(--color-text-faint)]">
          常用经验值：Doing 列 = 团队人数 × 1.5；Reviewing 列 = 团队人数 × 0.8。
        </p>
      </UiCard>

      <!-- DoD 模板 -->
      <UiCard padding="lg">
        <div class="flex items-baseline justify-between gap-2 mb-3">
          <div>
            <h4 class="m-0 text-base font-semibold text-[var(--color-text)]">
              DoD 默认模板（Definition of Done）
            </h4>
            <p class="m-0 text-[12px] text-[var(--color-text-muted)] mt-1">
              新建工作项时会自动复制这些检查项。状态拖到「已完成」前会校验是否全部勾选。
            </p>
          </div>
          <button
            v-if="canManage"
            type="button"
            class="text-[12px] text-[var(--color-primary)] hover:underline cursor-pointer"
            @click="applyDefaultDod"
          >
            填充推荐模板
          </button>
        </div>

        <div v-if="dodItems.length === 0" class="text-sm text-[var(--color-text-faint)] py-3">
          还没有任何 DoD 检查项。
        </div>
        <div v-else class="flex flex-col gap-2">
          <div
            v-for="(_, i) in dodItems"
            :key="i"
            class="flex items-center gap-2"
          >
            <span class="text-[11px] text-[var(--color-text-faint)] w-5 text-right">{{ i + 1 }}.</span>
            <UiInput
              v-model="dodItems[i]"
              :disabled="!canManage"
              placeholder="例如：代码已合并到主干"
            />
            <button
              v-if="canManage"
              type="button"
              class="w-8 h-8 inline-flex items-center justify-center rounded-md text-[var(--color-text-muted)] hover:bg-[var(--color-danger-soft)] hover:text-[var(--color-danger)] cursor-pointer"
              title="移除此项"
              @click="removeDodItem(i)"
            >
              <X :size="14" />
            </button>
          </div>
        </div>

        <UiButton
          v-if="canManage"
          variant="secondary"
          class="mt-3"
          @click="addDodItem"
        >
          <Plus :size="14" />
          添加检查项
        </UiButton>
      </UiCard>

      <!-- ════════════════════════════════════════════ -->
      <!-- 第二段：角色权限 -->
      <!-- ════════════════════════════════════════════ -->
      <UiCard padding="lg">
        <h3 class="m-0 text-lg font-bold text-[var(--color-text)] mb-1">角色权限</h3>
        <p class="m-0 text-[13px] text-[var(--color-text-muted)] mb-4">
          各角色在本项目中的权限配置。覆盖过的角色会以橙色圆点标记。点击角色可展开查看和编辑覆盖。
        </p>

        <div v-if="rolesLoading" class="flex items-center gap-1.5 text-sm text-[var(--color-text-muted)] py-4">
          <Loader2 :size="14" class="animate-spin" />
          加载角色…
        </div>

        <div v-else class="flex flex-col gap-2">
          <div
            v-for="rd in roleDefs"
            :key="rd.id"
            class="rounded-md border border-[var(--color-border)] overflow-hidden"
          >
            <!-- 角色行 -->
            <button
              type="button"
              class="w-full flex items-center gap-2.5 px-3 py-2.5 text-left transition-colors hover:bg-[var(--color-surface-soft)] cursor-pointer"
              @click="toggleExpand(rd.id)"
            >
              <!-- 覆盖标记：橙色圆点 -->
              <span
                v-if="hasOverride(rd.id)"
                class="w-2 h-2 rounded-full bg-[var(--color-warning)] shrink-0"
                title="已覆盖"
              />
              <span v-else class="w-2 h-2 rounded-full bg-transparent shrink-0" />

              <div class="flex-1 min-w-0">
                <div class="text-sm font-medium text-[var(--color-text)]">
                  {{ rd.name }}
                  <span
                    v-if="rd.is_default"
                    class="ml-1.5 text-[11px] text-[var(--color-text-faint)] font-normal"
                  >（默认）</span>
                </div>
                <div class="text-xs text-[var(--color-text-muted)] truncate">{{ rd.description }}</div>
              </div>

              <span class="text-[11px] text-[var(--color-text-faint)]">
                {{ effectivePermissions(rd).length }} 项权限
              </span>

              <component
                :is="expandedRoleId === rd.id ? ChevronUp : ChevronDown"
                :size="16"
                class="text-[var(--color-text-muted)] shrink-0"
              />
            </button>

            <!-- 展开的权限详情 -->
            <div v-if="expandedRoleId === rd.id" class="border-t border-[var(--color-border)] bg-[var(--color-surface-soft)] p-3">
              <!-- 编辑模式 -->
              <template v-if="editingOverride?.roleDefId === rd.id">
                <div class="text-xs text-[var(--color-text-soft)] mb-2">
                  勾选该角色在本项目中拥有的权限（覆盖模板权限）：
                </div>
                <div class="flex flex-col gap-3">
                  <div
                    v-for="group in PERMISSION_GROUPS"
                    :key="group.key"
                    class="flex flex-col gap-1"
                  >
                    <div class="text-[11px] font-semibold text-[var(--color-text-faint)] uppercase tracking-wide mb-0.5">
                      {{ group.label }}
                    </div>
                    <label
                      v-for="perm in group.perms"
                      :key="perm"
                      class="flex items-center gap-2 text-sm py-0.5 cursor-pointer select-none"
                    >
                      <input
                        type="checkbox"
                        :checked="editingOverride!.permissions.includes(perm)"
                        class="w-3.5 h-3.5 accent-[var(--color-primary)] cursor-pointer"
                        @change="toggleOverridePerm(perm)"
                      />
                      <span class="text-[var(--color-text)]">{{ PERMISSION_LABELS[perm] ?? perm }}</span>
                    </label>
                  </div>
                </div>
                <div class="flex items-center gap-2 mt-3">
                  <UiButton variant="primary" size="sm" :loading="savingOverride" @click="saveOverride">
                    保存覆盖
                  </UiButton>
                  <UiButton variant="secondary" size="sm" @click="cancelEditOverride">
                    取消
                  </UiButton>
                </div>
              </template>

              <!-- 查看模式（模板权限 / 已覆盖权限） -->
              <template v-else>
                <div v-if="hasOverride(rd.id)" class="flex items-center gap-1.5 mb-2">
                  <span class="w-1.5 h-1.5 rounded-full bg-[var(--color-warning)]" />
                  <span class="text-xs text-[var(--color-warning)] font-medium">已覆盖</span>
                </div>
                <div v-else class="text-xs text-[var(--color-text-faint)] mb-2">
                  使用模板权限
                </div>

                <div class="flex flex-col gap-1">
                  <div
                    v-for="group in PERMISSION_GROUPS"
                    :key="group.key"
                  >
                    <template
                      v-for="perm in group.perms"
                      :key="perm"
                    >
                      <div
                        v-if="effectivePermissions(rd).includes(perm)"
                        class="inline-flex items-center gap-1 mr-2 mb-1 px-1.5 py-0.5 rounded text-[11px]
                               bg-[var(--color-primary-soft)] text-[var(--color-primary)]"
                      >
                        {{ PERMISSION_LABELS[perm] ?? perm }}
                      </div>
                    </template>
                  </div>
                </div>

                <div class="flex items-center gap-2 mt-3">
                  <UiButton variant="secondary" size="sm" @click="startEditOverride(rd)">
                    编辑覆盖
                  </UiButton>
                  <UiButton
                    v-if="hasOverride(rd.id)"
                    variant="secondary"
                    size="sm"
                    @click="resetOverride(rd.id, rd.name)"
                  >
                    重置为模板
                  </UiButton>
                </div>
              </template>
            </div>
          </div>
        </div>
      </UiCard>

      <!-- ════════════════════════════════════════════ -->
      <!-- 第三段：危险操作 -->
      <!-- ════════════════════════════════════════════ -->
      <UiCard
        v-if="isOwner"
        padding="lg"
        class="border-[var(--color-danger)]/30"
      >
        <div class="flex items-start gap-3">
          <AlertTriangle :size="18" class="text-[var(--color-danger)] shrink-0 mt-0.5" />
          <div class="flex-1">
            <h3 class="m-0 text-base font-semibold text-[var(--color-text)]">危险操作</h3>
            <p class="m-0 text-[12px] text-[var(--color-text-muted)] mt-1">
              这些操作不可撤销，请谨慎执行。
            </p>

            <div class="flex items-center justify-between mt-4 py-3 px-4 rounded-md bg-[var(--color-surface-soft)]">
              <div>
                <div class="text-sm font-medium text-[var(--color-text)]">
                  {{ store.current.status === 'archived' ? '重新激活项目' : '归档项目' }}
                </div>
                <div class="text-xs text-[var(--color-text-muted)] mt-0.5">
                  {{ store.current.status === 'archived'
                    ? '项目当前已归档。重新激活后恢复读写。'
                    : '归档后项目变为只读，不可创建新工作项、文档等。' }}
                </div>
              </div>
              <UiButton
                :variant="store.current.status === 'archived' ? 'primary' : 'secondary'"
                size="sm"
                @click="store.current.status === 'archived' ? unarchiveProject() : archiveProject()"
              >
                {{ store.current.status === 'archived' ? '重新激活' : '归档项目' }}
              </UiButton>
            </div>

            <div class="flex items-center justify-between mt-2 py-3 px-4 rounded-md bg-[var(--color-danger-soft)]">
              <div>
                <div class="text-sm font-medium text-[var(--color-danger)]">删除项目</div>
                <div class="text-xs text-[var(--color-text-muted)] mt-0.5">
                  永久删除项目及其所有数据：工作项、文档、画板、仓库等。无法恢复。
                </div>
              </div>
              <UiButton
                variant="danger"
                size="sm"
                :loading="deleting"
                @click="confirmingDelete = true"
              >
                删除项目
              </UiButton>
            </div>
          </div>
        </div>

        <!-- 删除二次确认 -->
        <div v-if="confirmingDelete" class="mt-4 p-4 rounded-md border border-[var(--color-danger)]/40 bg-[var(--color-danger-soft)]">
          <p class="text-sm text-[var(--color-text)] mb-3">
            真的要删除项目 <strong>{{ store.current.name }}</strong> 吗？此操作<strong>永久不可逆</strong>。
          </p>
          <div class="flex items-center gap-2">
            <UiButton variant="danger" size="sm" :loading="deleting" @click="doDeleteProject">
              确认删除
            </UiButton>
            <UiButton variant="secondary" size="sm" :disabled="deleting" @click="confirmingDelete = false">
              取消
            </UiButton>
          </div>
        </div>
      </UiCard>
    </template>
  </div>
</template>
