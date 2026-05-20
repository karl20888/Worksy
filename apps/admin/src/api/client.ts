import axios, { AxiosError, type AxiosInstance } from 'axios'
import { ElMessage } from 'element-plus'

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
      if (!location.pathname.startsWith('/auth/')) {
        location.replace('/auth/login')
      }
    } else if (status && status >= 400) {
      ElMessage.error(message)
    } else if (!error.response) {
      ElMessage.error('网络错误，请稍后重试')
    }

    return Promise.reject(error)
  },
)

export default client
