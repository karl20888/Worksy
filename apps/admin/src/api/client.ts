import axios, { AxiosError, type AxiosInstance } from 'axios'
import { toast } from '@/ui/toast'
import { clearDesignAiSeed } from '@/api/designAiSeed'

export interface ApiErrorBody {
  code: string
  message: string
  details?: unknown
}

const client: AxiosInstance = axios.create({
  baseURL: '/api',
  timeout: 15000,
})

client.interceptors.request.use((config) => {
  const token = localStorage.getItem('worksy_token')
  if (token) {
    config.headers = config.headers ?? {}
    config.headers.Authorization = `Bearer ${token}`
  }
  return config
})

client.interceptors.response.use(
  (response) => response,
  (error: AxiosError<ApiErrorBody>) => {
    const status = error.response?.status
    const body = error.response?.data
    const message = body?.message || error.message || '请求失败'

    if (status === 401) {
      localStorage.removeItem('worksy_token')
      clearDesignAiSeed() // token 失效即清掉注入的设计 AI JWT 凭据，避免残留
      if (!location.pathname.startsWith('/auth/')) {
        location.replace('/auth/login')
      }
    } else if (status && status >= 400) {
      toast.error(message)
    } else if (!error.response) {
      toast.error('网络错误，请稍后重试')
    }

    return Promise.reject(error)
  },
)

/** 从未知异常中提取后端 message（axios 错误优先），供 catch 块做类型安全提示。 */
export function errMsg(e: unknown, fallback: string): string {
  if (axios.isAxiosError<ApiErrorBody>(e)) {
    return e.response?.data?.message ?? fallback
  }
  return fallback
}

export default client
