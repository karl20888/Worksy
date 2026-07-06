<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch, type FunctionalComponent } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  Building2,
  Check,
  ChevronDown,
  ChevronRight,
  Home,
  FolderKanban,
  LayoutDashboard,
  LogOut,
  MessageSquare,
  Search,
  KeyRound,
  Settings,
  UserRound,
  type LucideProps,
} from 'lucide-vue-next'
import {
  DropdownMenuRoot,
  DropdownMenuTrigger,
  DropdownMenuPortal,
  DropdownMenuContent,
  DropdownMenuItem,
} from 'reka-ui'
import { useAuthStore } from '@/stores/auth'
import { useNotificationStore } from '@/stores/notification'
import NotificationBell from '@/components/NotificationBell.vue'
import ThemeToggle from '@/components/ThemeToggle.vue'
import SearchPalette from '@/components/SearchPalette.vue'
import ShortcutCheatsheet from '@/components/ShortcutCheatsheet.vue'
import { UiAvatar } from '@/ui'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const notify = useNotificationStore()

const displayName = computed(() => auth.user?.display_name ?? auth.user?.username ?? '未登录')
const roleLabel = computed(() =>
  auth.user?.system_role === 'super_admin' ? '系统管理员' : '成员',
)

type LucideIcon = FunctionalComponent<LucideProps>

interface NavChild {
  path: string
  label: string
}

interface NavItem {
  path: string
  label: string
  icon: LucideIcon
  desc: string
  /** 激活判断前缀集（默认用 path） */
  activePrefixes?: string[]
  /** 仅系统管理员可见 */
  superAdminOnly?: boolean
  /** 二级菜单：父项激活时展开 */
  children?: NavChild[]
}

const NAV: NavItem[] = [
  { path: '/chat',     label: 'AI 对话', icon: MessageSquare,     desc: '聊天·生图·视频' },
  { path: '/',          label: '工作台',  icon: Home,             desc: '我的一天' },
  { path: '/projects',  label: '项目',    icon: FolderKanban,     desc: '看板/迭代/文档' },
  { path: '/dashboard', label: '驾驶舱',  icon: LayoutDashboard,  desc: '甘特·燃尽·趋势' },
  {
    path: '/settings/llm-providers',
    label: '系统配置',
    icon: Settings,
    desc: 'LLM·全局设置',
    activePrefixes: ['/settings/llm', '/settings/system', '/settings/users', '/settings/roles'],
    superAdminOnly: true,
    children: [
      { path: '/settings/llm-providers', label: '供应商管理' },
      { path: '/settings/llm-models', label: '模型配置' },
      { path: '/settings/system', label: '参数设置' },
      { path: '/settings/users', label: '用户管理' },
      { path: '/settings/roles', label: '角色权限' },
    ],
  },
]

const visibleNav = computed(() =>
  NAV.filter((i) => !i.superAdminOnly || auth.user?.system_role === 'super_admin'),
)

function isActive(item: NavItem): boolean {
  const prefixes = item.activePrefixes ?? [item.path]
  return prefixes.some((p) => (p === '/' ? route.path === '/' : route.path.startsWith(p)))
}

function go(p: string) {
  if (route.path !== p) router.push(p)
}

async function onLogout() {
  notify.disconnect()
  notify.clearLocal()
  auth.logout()
  await router.push({ name: 'login' })
}

const searchOpen = ref(false)
const cheatsheetOpen = ref(false)
const orgMenuOpen = ref(false)
const orgMenuRef = ref<HTMLDivElement>()

/** 点击外部关闭组织下拉 */
function onOrgMenuClickOutside(e: MouseEvent) {
  if (orgMenuRef.value && !orgMenuRef.value.contains(e.target as Node)) {
    orgMenuOpen.value = false
  }
}
watch(orgMenuOpen, (open) => {
  if (open) {
    document.addEventListener('click', onOrgMenuClickOutside)
  } else {
    document.removeEventListener('click', onOrgMenuClickOutside)
  }
})

async function onSwitchOrg(orgId: number) {
  if (orgId === auth.currentOrgId) {
    orgMenuOpen.value = false
    return
  }
  try {
    await auth.switchOrg(orgId)
  } catch {
    // switchOrg 内部已通过 axios interceptor 弹出错误提示，此处仅阻止后续导航
    orgMenuOpen.value = false
    return
  }
  orgMenuOpen.value = false
  // 切到项目列表，让所有视图用新 token 重新拉数据
  router.push('/projects')
}

function isFormElement(el: EventTarget | null): boolean {
  const tag = (el as HTMLElement | null)?.tagName?.toLowerCase()
  return tag === 'input' || tag === 'textarea' || tag === 'select'
}

function onGlobalKeydown(e: KeyboardEvent) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault()
    searchOpen.value = true
    return
  }
  if (isFormElement(e.target)) return
  if (e.key === '/' && !searchOpen.value) {
    e.preventDefault()
    searchOpen.value = true
    return
  }
  if (e.key === '?') {
    e.preventDefault()
    cheatsheetOpen.value = true
    return
  }
}
onMounted(() => document.addEventListener('keydown', onGlobalKeydown))
onBeforeUnmount(() => document.removeEventListener('keydown', onGlobalKeydown))
</script>

<template>
  <div class="h-screen flex flex-col bg-[var(--color-bg)]">
    <!-- ============ 顶栏 ============ -->
    <header
      class="h-[60px] shrink-0 flex items-center justify-between px-6 bg-[var(--color-surface)] border-b border-[var(--color-border)]"
    >
      <!-- 品牌 -->
      <div class="flex items-center gap-2.5">
        <div
          class="w-9 h-9 rounded-[10px] flex items-center justify-center text-white font-extrabold shadow-[0_4px_14px_rgba(59,111,224,0.35)]"
          style="background: linear-gradient(135deg, #4f7df3, #6c5ce7);"
        >
          W
        </div>
        <span class="font-extrabold text-[19px] tracking-wide text-[var(--color-text)]">Worksy</span>
        <span class="text-[13px] text-[var(--color-text-muted)] pl-3 ml-1 border-l border-[var(--color-border)]">
          敏捷协作工作台
        </span>
      </div>

      <!-- 顶栏右侧：搜索 + 主题 + 通知 + 用户 -->
      <div class="flex items-center gap-3">
        <button
          class="inline-flex items-center gap-2 h-9 pl-2.5 pr-3 min-w-[180px] text-[13px] rounded-full
                 bg-[var(--color-surface-soft)] border border-[var(--color-border)]
                 text-[var(--color-text-muted)] cursor-pointer transition-colors
                 hover:bg-[var(--color-primary-soft)] hover:text-[var(--color-primary)] hover:border-[var(--color-primary)]"
          title="全局搜索 (⌘K / Ctrl+K)"
          @click="searchOpen = true"
        >
          <Search :size="16" />
          <span class="flex-1 text-left">搜索</span>
          <span class="kbd">⌘K</span>
        </button>

        <ThemeToggle />

        <!-- 组织切换器 -->
        <div ref="orgMenuRef" class="relative">
          <button
            type="button"
            class="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-[13px] cursor-pointer transition-colors
                   hover:bg-[var(--color-surface-soft)] focus:outline-none focus-visible:ring-2 focus-visible:ring-[var(--color-primary)]"
            @click="orgMenuOpen = !orgMenuOpen"
          >
            <Building2 :size="16" class="text-[var(--color-text-muted)]" />
            <span class="font-medium text-[var(--color-text)] max-w-[120px] truncate">
              {{ auth.currentOrg?.name ?? '选择组织' }}
            </span>
            <ChevronDown :size="14" class="text-[var(--color-text-muted)] transition-transform" :class="{ 'rotate-180': orgMenuOpen }" />
          </button>
          <Transition name="org-drop">
            <div
              v-if="orgMenuOpen"
              class="absolute right-0 top-full mt-1.5 z-50 min-w-[200px] rounded-lg p-1
                     bg-[var(--color-surface)] border border-[var(--color-border)]
                     shadow-[var(--shadow-lg)]"
            >
              <button
                v-for="org in auth.organizations"
                :key="org.id"
                type="button"
                class="w-full flex items-center gap-2 px-3 py-2 rounded-md text-sm cursor-pointer transition-colors
                       hover:bg-[var(--color-surface-soft)]"
                :class="org.id === auth.currentOrgId ? 'text-[var(--color-primary)] font-semibold' : 'text-[var(--color-text)]'"
                @click="onSwitchOrg(org.id)"
              >
                <Building2 :size="14" />
                <span class="flex-1 text-left truncate">{{ org.name }}</span>
                <Check v-if="org.id === auth.currentOrgId" :size="14" />
              </button>
              <hr class="my-1 border-[var(--color-border)]" />
              <button
                v-if="auth.currentOrg?.org_role === 'org_admin'"
                type="button"
                class="w-full flex items-center gap-2 px-3 py-2 rounded-md text-sm cursor-pointer transition-colors
                       text-[var(--color-text)] hover:bg-[var(--color-surface-soft)]"
                @click="router.push('/settings/organization'); orgMenuOpen = false"
              >
                <Settings :size="14" />
                管理组织
              </button>
              <button
                type="button"
                class="w-full flex items-center gap-2 px-3 py-2 rounded-md text-sm cursor-pointer transition-colors
                       text-[var(--color-primary)] hover:bg-[var(--color-primary-soft)]"
                @click="router.push('/settings/organization?action=create'); orgMenuOpen = false"
              >
                <span class="text-base leading-none">+</span>
                创建新组织
              </button>
            </div>
          </Transition>
        </div>

        <NotificationBell />

        <DropdownMenuRoot>
          <DropdownMenuTrigger as-child>
            <button
              type="button"
              class="flex items-center gap-2 px-2 py-1 rounded-lg cursor-pointer transition-colors
                     hover:bg-[var(--color-surface-soft)] focus:outline-none focus-visible:ring-2 focus-visible:ring-[var(--color-primary)]"
            >
              <UiAvatar :name="displayName" :src="auth.user?.avatar_url" :size="32" />
              <div class="flex flex-col leading-tight text-left">
                <span class="text-[13px] font-semibold text-[var(--color-text)]">{{ displayName }}</span>
                <span class="text-[11px] text-[var(--color-text-faint)]">{{ roleLabel }}</span>
              </div>
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuPortal>
            <DropdownMenuContent
              align="end"
              :side-offset="6"
              class="z-50 min-w-[160px] rounded-lg p-1
                     bg-[var(--color-surface)] border border-[var(--color-border)]
                     shadow-[var(--shadow-lg)]"
            >
              <DropdownMenuItem
                class="flex items-center gap-2 px-3 py-2 rounded-md text-sm text-[var(--color-text)]
                       cursor-pointer outline-none select-none
                       data-[highlighted]:bg-[var(--color-surface-soft)]"
                @select="router.push({ name: 'profile-settings' })"
              >
                <UserRound :size="14" />
                个人设置
              </DropdownMenuItem>
              <DropdownMenuItem
                class="flex items-center gap-2 px-3 py-2 rounded-md text-sm text-[var(--color-text)]
                       cursor-pointer outline-none select-none
                       data-[highlighted]:bg-[var(--color-surface-soft)]"
                @select="router.push({ name: 'git-tokens' })"
              >
                <KeyRound :size="14" />
                Git 令牌
              </DropdownMenuItem>
              <DropdownMenuItem
                class="flex items-center gap-2 px-3 py-2 rounded-md text-sm text-[var(--color-text)]
                       cursor-pointer outline-none select-none
                       data-[highlighted]:bg-[var(--color-surface-soft)] data-[highlighted]:text-[var(--color-danger)]"
                @select="onLogout"
              >
                <LogOut :size="14" />
                退出登录
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenuPortal>
        </DropdownMenuRoot>
      </div>
    </header>

    <!-- ============ 主体（侧栏 + 主区） ============ -->
    <div class="flex-1 flex min-h-0">
      <!-- 侧栏 -->
      <aside
        class="w-[220px] shrink-0 flex flex-col gap-3.5 px-3 py-4
               bg-[var(--color-surface)] border-r border-[var(--color-border)]"
      >
        <div class="px-3 py-1 text-[11px] font-bold tracking-[1.5px] uppercase text-[var(--color-text-faint)]">
          主菜单
        </div>

        <nav class="flex flex-col gap-1">
          <template v-for="item in visibleNav" :key="item.path">
            <button
              type="button"
              class="group relative flex items-center gap-2.5 px-3 py-2.5 rounded-[10px] overflow-hidden
                     cursor-pointer transition-colors text-left
                     hover:bg-[var(--color-surface-soft)]"
              :class="isActive(item) && 'bg-[var(--color-primary-soft)]'"
              @click="go(item.path)"
            >
              <!-- 激活态左侧高亮条 -->
              <span
                v-if="isActive(item)"
                class="absolute left-0 top-1/4 bottom-1/4 w-[3px] rounded-r bg-[var(--color-primary)]"
              />

              <span
                class="w-9 h-9 rounded-[9px] flex items-center justify-center border transition-colors shrink-0"
                :class="
                  isActive(item)
                    ? 'bg-[var(--color-primary)] text-white border-transparent'
                    : 'bg-[var(--color-surface-soft)] text-[var(--color-text-muted)] border-[var(--color-border)]'
                "
              >
                <component :is="item.icon" :size="18" />
              </span>

              <div class="flex-1 min-w-0">
                <div
                  class="text-sm font-semibold"
                  :class="isActive(item) ? 'text-[var(--color-primary)]' : 'text-[var(--color-text)]'"
                >
                  {{ item.label }}
                </div>
                <div class="text-[11px] mt-px text-[var(--color-text-faint)]">{{ item.desc }}</div>
              </div>

              <ChevronRight
                :size="16"
                class="transition-all"
                :class="[
                  isActive(item)
                    ? 'text-[var(--color-primary)] opacity-100 translate-x-0'
                    : 'text-[var(--color-text-faint)] opacity-0 -translate-x-1 group-hover:opacity-100 group-hover:translate-x-0',
                  item.children && isActive(item) ? 'rotate-90' : '',
                ]"
              />
            </button>

            <!-- 二级菜单：父项激活时展开（树形导轨风） -->
            <Transition name="submenu">
              <div
                v-if="item.children && isActive(item)"
                class="grid [grid-template-rows:1fr]"
              >
                <div class="overflow-hidden min-h-0">
                  <div class="relative flex flex-col gap-0.5 pt-0.5 pb-1">
                    <!-- 导轨：对齐父项图标中轴 -->
                    <span
                      class="absolute left-[30px] top-1 bottom-1.5 w-px bg-[var(--color-border)] pointer-events-none z-10"
                    />
                    <button
                      v-for="c in item.children"
                      :key="c.path"
                      type="button"
                      class="relative pl-[58px] pr-3 py-1.5 rounded-md text-[13px] text-left cursor-pointer transition-colors
                             hover:bg-[var(--color-surface-soft)]"
                      :class="
                        route.path === c.path
                          ? 'text-[var(--color-primary)] font-semibold'
                          : 'text-[var(--color-text-muted)] hover:text-[var(--color-text)]'
                      "
                      @click="go(c.path)"
                    >
                      <!-- 激活标记：压在导轨上的小亮条，呼应父项 3px 高亮条 -->
                      <span
                        v-if="route.path === c.path"
                        class="absolute left-[29px] top-1/2 -translate-y-1/2 w-[3px] h-4 rounded-full bg-[var(--color-primary)] z-20"
                      />
                      {{ c.label }}
                    </button>
                  </div>
                </div>
              </div>
            </Transition>
          </template>
        </nav>

        <!-- 底部快捷键提示 -->
        <div class="mt-auto">
          <button
            type="button"
            class="w-full flex items-center gap-2.5 px-3 py-2.5 rounded-[10px] text-left
                   bg-[var(--color-surface-soft)] border border-[var(--color-border)]
                   cursor-pointer transition-colors
                   hover:bg-[var(--color-primary-soft)] hover:border-[var(--color-primary)]"
            @click="cheatsheetOpen = true"
          >
            <div class="text-lg shrink-0">⌨️</div>
            <div class="text-xs leading-snug text-[var(--color-text-soft)]">
              <b class="text-[var(--color-text)]">键盘快捷键</b><br />
              <span class="text-[var(--color-text-muted)]">
                点开或按 <span class="kbd">?</span> 查看
              </span>
            </div>
          </button>
        </div>
      </aside>

      <!-- 主区 -->
      <main class="flex-1 min-w-0 overflow-y-auto bg-[var(--color-bg)] p-6">
        <router-view v-slot="{ Component }">
          <transition name="fade-up" mode="out-in">
            <component :is="Component" :key="`${route.fullPath}::${auth.currentOrgId}`" />
          </transition>
        </router-view>
      </main>
    </div>

    <SearchPalette v-model="searchOpen" />
    <ShortcutCheatsheet v-model="cheatsheetOpen" />
  </div>
</template>

<style scoped>
/* 组织下拉过渡 */
.org-drop-enter-active,
.org-drop-leave-active {
  transition: all 0.15s ease;
}
.org-drop-enter-from,
.org-drop-leave-to {
  opacity: 0;
  transform: translateY(-4px);
}

.fade-up-enter-active,
.fade-up-leave-active {
  transition: all 0.22s ease;
}
.fade-up-enter-from {
  opacity: 0;
  transform: translateY(8px);
}
.fade-up-leave-to {
  opacity: 0;
  transform: translateY(-4px);
}

/* 二级菜单展开/收起：grid-rows 0fr→1fr 高度动画 */
.submenu-enter-active,
.submenu-leave-active {
  transition:
    grid-template-rows 0.2s ease,
    opacity 0.2s ease;
}
.submenu-enter-from,
.submenu-leave-to {
  grid-template-rows: 0fr;
  opacity: 0;
}
</style>
