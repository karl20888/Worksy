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
import { clearDesignAiSeed } from '@/api/designAiSeed'

const TOKEN_KEY = 'worksy_token'

export const useAuthStore = defineStore('auth', () => {
  const token = ref<string | null>(localStorage.getItem(TOKEN_KEY))
  const user = ref<PublicUser | null>(null)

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
    return result.user
  }

  async function register(payload: RegisterPayload) {
    const result = await apiRegister(payload)
    setToken(result.token)
    user.value = result.user
    return result.user
  }

  async function fetchMe() {
    user.value = await apiFetchMe()
    return user.value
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
    clearDesignAiSeed() // 同时清掉注入到共享 localStorage 的设计 AI JWT 凭据，与 worksy_token 同生命周期
  }

  return {
    token,
    user,
    isAuthenticated,
    isSuperAdmin,
    login,
    register,
    fetchMe,
    logout,
    updatePreference,
  }
})
