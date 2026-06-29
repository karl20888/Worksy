import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import {
  fetchMe as apiFetchMe,
  login as apiLogin,
  register as apiRegister,
  updatePreference as apiUpdatePreference,
  type LoginPayload,
  type PublicUser,
  type RegisterPayload,
} from '@/api/auth'
import {
  listOrganizations,
  switchOrganization as apiSwitchOrg,
  type Organization,
} from '@/api/organizations'
import { clearDesignAiSeed } from '@/api/designAiSeed'

const TOKEN_KEY = 'worksy_token'

export const useAuthStore = defineStore('auth', () => {
  const token = ref<string | null>(localStorage.getItem(TOKEN_KEY))
  const user = ref<PublicUser | null>(null)
  const organizations = ref<Organization[]>([])
  const currentOrgId = ref<number | null>(null)
  const currentOrg = computed(() =>
    organizations.value.find((o) => o.id === currentOrgId.value) ?? null,
  )

  const isAuthenticated = computed(() => !!token.value)
  const isSuperAdmin = computed(() => user.value?.system_role === 'super_admin')

  function setToken(value: string | null) {
    token.value = value
    if (value) {
      localStorage.setItem(TOKEN_KEY, value)
    } else {
      localStorage.removeItem(TOKEN_KEY)
    }
  }

  async function login(payload: LoginPayload) {
    const result = await apiLogin(payload)
    setToken(result.token)
    user.value = result.user
    await fetchOrganizations()
    return result.user
  }

  async function register(payload: RegisterPayload) {
    const result = await apiRegister(payload)
    setToken(result.token)
    user.value = result.user
    await fetchOrganizations()
    return result.user
  }

  async function fetchMe() {
    user.value = await apiFetchMe()
    return user.value
  }

  async function fetchOrganizations() {
    organizations.value = await listOrganizations()
    // 首次加载或 token 切换后，取列表第一个组织作为当前组织
    if (!currentOrgId.value && organizations.value.length > 0) {
      currentOrgId.value = organizations.value[0].id
    }
  }

  async function switchOrg(orgId: number) {
    const result = await apiSwitchOrg(orgId)
    setToken(result.token)
    currentOrgId.value = result.org_id
    await fetchMe()
    // 组织切换后重新加载组织列表（org_role 等可能变化）
    await fetchOrganizations()
  }

  async function updatePreference(key: string, value: unknown) {
    await apiUpdatePreference(key, value)
    if (user.value) {
      user.value.preferences ??= {}
      user.value.preferences[key] = value
    }
  }

  function logout() {
    setToken(null)
    user.value = null
    organizations.value = []
    currentOrgId.value = null
    clearDesignAiSeed() // 同时清掉注入到共享 localStorage 的设计 AI JWT 凭据，与 worksy_token 同生命周期
  }

  return {
    token,
    user,
    organizations,
    currentOrgId,
    currentOrg,
    isAuthenticated,
    isSuperAdmin,
    login,
    register,
    fetchMe,
    fetchOrganizations,
    switchOrg,
    logout,
    updatePreference,
  }
})
