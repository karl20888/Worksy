import { createApp } from 'vue'
import { createPinia } from 'pinia'

// vue-ganttastic 用到的 dayjs 插件（卸载 element-plus 后没人 extend 了，要手动补回来）
import dayjs from 'dayjs'
import isSameOrBefore from 'dayjs/plugin/isSameOrBefore'
import isSameOrAfter from 'dayjs/plugin/isSameOrAfter'
import customParseFormat from 'dayjs/plugin/customParseFormat'
import advancedFormat from 'dayjs/plugin/advancedFormat'
import 'dayjs/locale/zh-cn'

dayjs.extend(isSameOrBefore)
dayjs.extend(isSameOrAfter)
dayjs.extend(customParseFormat)
dayjs.extend(advancedFormat)
dayjs.locale('zh-cn')

import App from './App.vue'
import router from './router'

import './styles/tailwind.css'
import './styles/global.css'

const app = createApp(App)

app.use(createPinia())
app.use(router)

app.config.errorHandler = (err, _instance, info) => {
  if ((err as { isAxiosError?: boolean })?.isAxiosError) return
  console.error('[Vue]', info, err)
}

window.addEventListener('unhandledrejection', (e) => {
  if ((e.reason as { isAxiosError?: boolean })?.isAxiosError) {
    e.preventDefault()
  }
})

app.mount('#app')
