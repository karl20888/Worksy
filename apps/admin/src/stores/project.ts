import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { getProject, type Project, type ProjectRole } from '@/api/projects'
import { listMembers, type Member } from '@/api/members'
import { listIterations, type Iteration } from '@/api/iterations'

export const useProjectStore = defineStore('project', () => {
  const current = ref<Project | null>(null)
  const members = ref<Member[]>([])
  const iterations = ref<Iteration[]>([])
  const selectedIterationId = ref<number | null>(null)
  const loading = ref(false)

  const myRole = computed<ProjectRole | null>(() => current.value?.my_role ?? null)
  const isOwner = computed(() => myRole.value === 'owner')
  const canManage = computed(() => myRole.value === 'owner' || myRole.value === 'pm')
  const selectedIteration = computed<Iteration | null>(() => {
    if (selectedIterationId.value == null) return null
    return iterations.value.find((i) => i.id === selectedIterationId.value) ?? null
  })

  async function enter(projectId: number) {
    if (current.value?.id === projectId && !loading.value) return
    loading.value = true
    try {
      const [proj, mems, iters] = await Promise.all([
        getProject(projectId),
        listMembers(projectId),
        listIterations(projectId),
      ])
      current.value = proj
      members.value = mems
      iterations.value = iters
      // 默认选中 active 迭代，否则最新一个
      if (selectedIterationId.value == null && iters.length > 0) {
        const active = iters.find((i) => i.status === 'active') ?? iters[0]
        selectedIterationId.value = active.id
      }
    } finally {
      loading.value = false
    }
  }

  function leave() {
    current.value = null
    members.value = []
    iterations.value = []
    selectedIterationId.value = null
  }

  async function reloadMembers() {
    if (!current.value) return
    members.value = await listMembers(current.value.id)
  }

  async function reloadIterations() {
    if (!current.value) return
    iterations.value = await listIterations(current.value.id)
  }

  function memberOf(userId: number | null | undefined): Member | undefined {
    if (userId == null) return undefined
    return members.value.find((m) => m.user_id === userId)
  }

  return {
    current,
    members,
    iterations,
    selectedIterationId,
    selectedIteration,
    loading,
    myRole,
    isOwner,
    canManage,
    enter,
    leave,
    reloadMembers,
    reloadIterations,
    memberOf,
  }
})
