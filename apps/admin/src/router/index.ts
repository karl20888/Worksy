import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'
import { useAuthStore } from '@/stores/auth'

// 所有路由组件改为同步 import：
// WSL2 + Chrome 场景下 Vite 拆出来的 dynamic chunk 经常触发
// net::ERR_CACHE_READ_FAILURE，整条路由链 fail。Worksy 是内网工具，
// 首屏多吃一点 bundle 体积换永不再爆，划算。
import AuthLayout from '@/layouts/AuthLayout.vue'
import DefaultLayout from '@/layouts/DefaultLayout.vue'
import Login from '@/views/auth/Login.vue'
import Register from '@/views/auth/Register.vue'
import AcceptInvite from '@/views/auth/AcceptInvite.vue'
import Workspace from '@/views/workspace/Index.vue'
import ProjectList from '@/views/project/ProjectList.vue'
import WorkItemPage from '@/views/WorkItemPage.vue'

import DashboardLayout from '@/views/dashboard/DashboardLayout.vue'
import BossOverview from '@/views/dashboard/BossOverview.vue'
import BossGantt from '@/views/dashboard/BossGantt.vue'
import BurndownView from '@/views/dashboard/BurndownView.vue'
import VelocityView from '@/views/dashboard/VelocityView.vue'
import AuditOverview from '@/views/dashboard/AuditOverview.vue'
import MailQueue from '@/views/dashboard/MailQueue.vue'

import ProjectLayout from '@/views/project/ProjectLayout.vue'
import ProjectOverview from '@/views/project/ProjectOverview.vue'
import ProjectBoard from '@/views/project/ProjectBoard.vue'
import ProjectWorkItems from '@/views/project/ProjectWorkItems.vue'
import ProjectIterations from '@/views/project/ProjectIterations.vue'
import ProjectTestCases from '@/views/project/ProjectTestCases.vue'
import TestCaseDetail from '@/views/project/TestCaseDetail.vue'
import ProjectDocs from '@/views/project/ProjectDocs.vue'
import ProjectGantt from '@/views/project/ProjectGantt.vue'
import ProjectMembers from '@/views/project/ProjectMembers.vue'
import ProjectActivity from '@/views/project/ProjectActivity.vue'
import ProjectSettings from '@/views/project/ProjectSettings.vue'
import ProjectDrawings from '@/views/project/ProjectDrawings.vue'
import DrawingDetail from '@/views/project/DrawingDetail.vue'
import ProjectDesigns from '@/views/project/ProjectDesigns.vue'
import DesignDetail from '@/views/project/DesignDetail.vue'
import ProjectCode from '@/views/project/ProjectCode.vue'
import RepoDetail from '@/views/project/RepoDetail.vue'
import CompareView from '@/views/project/CompareView.vue'
import CodeSearchView from '@/views/project/CodeSearchView.vue'
import ReleaseList from '@/views/project/ReleaseList.vue'
import PrList from '@/views/project/PrList.vue'
import PrDetail from '@/views/project/PrDetail.vue'
import GitTokens from '@/views/settings/GitTokens.vue'
import LlmProviders from '@/views/settings/LlmProviders.vue'
import ModelConfigs from '@/views/settings/ModelConfigs.vue'
import SystemSettings from '@/views/settings/SystemSettings.vue'
import ProfileSettings from '@/views/settings/ProfileSettings.vue'
import UserManagement from '@/views/admin/UserManagement.vue'
import RoleManagement from '@/views/admin/RoleManagement.vue'
import OrganizationSettings from '@/views/admin/OrganizationSettings.vue'
import AiChat from '@/views/ai-chat/AiChat.vue'

const routes: RouteRecordRaw[] = [
  {
    path: '/auth',
    component: AuthLayout,
    meta: { public: true },
    children: [
      { path: '', redirect: '/auth/login' },
      { path: 'login', name: 'login', component: Login },
      { path: 'register', name: 'register', component: Register },
    ],
  },
  {
    path: '/accept-invite',
    name: 'accept-invite',
    component: AcceptInvite,
    meta: { public: true },
  },
  {
    path: '/',
    component: DefaultLayout,
    children: [
      { path: '', name: 'workspace', component: Workspace },
      { path: 'projects', name: 'projects', component: ProjectList },
      { path: 'work-items/:id', name: 'work-item-page', component: WorkItemPage },
      { path: 'settings/git-tokens', name: 'git-tokens', component: GitTokens },
      { path: 'settings/profile', name: 'profile-settings', component: ProfileSettings },
      { path: 'settings/llm-providers', name: 'llm-providers', component: LlmProviders, meta: { requiresSuperAdmin: true } },
      { path: 'settings/llm-models', name: 'llm-models', component: ModelConfigs, meta: { requiresSuperAdmin: true } },
      { path: 'settings/system', name: 'system-settings', component: SystemSettings, meta: { requiresSuperAdmin: true } },
      { path: 'settings/users', name: 'user-management', component: UserManagement, meta: { requiresSuperAdmin: true } },
      { path: 'settings/roles', name: 'settings-roles', component: RoleManagement, meta: { requiresSuperAdmin: true } },
      { path: 'settings/organization', name: 'settings-organization', component: OrganizationSettings },
      { path: 'chat', name: 'ai-chat', component: AiChat },
      {
        path: 'dashboard',
        component: DashboardLayout,
        children: [
          { path: '', redirect: { name: 'dashboard-overview' } },
          { path: 'overview', name: 'dashboard-overview', component: BossOverview },
          { path: 'gantt', name: 'dashboard-gantt', component: BossGantt },
          { path: 'burndown', name: 'dashboard-burndown', component: BurndownView },
          { path: 'velocity', name: 'dashboard-velocity', component: VelocityView },
          { path: 'audit', name: 'dashboard-audit', component: AuditOverview, meta: { requiresSuperAdmin: true } },
          { path: 'mail', name: 'dashboard-mail', component: MailQueue, meta: { requiresSuperAdmin: true } },
        ],
      },
      {
        path: 'projects/:id',
        component: ProjectLayout,
        children: [
          { path: '', redirect: { name: 'project-overview' } },
          { path: 'overview', name: 'project-overview', component: ProjectOverview },
          { path: 'board', name: 'project-board', component: ProjectBoard },
          { path: 'list', name: 'project-list', component: ProjectWorkItems },
          { path: 'iterations', name: 'project-iterations', component: ProjectIterations },
          { path: 'test-cases', name: 'project-test-cases', component: ProjectTestCases },
          {
            path: 'test-cases/:tcId',
            name: 'project-test-case-detail',
            component: TestCaseDetail,
            props: true,
          },
          { path: 'docs', name: 'project-docs', component: ProjectDocs },
          { path: 'drawings', name: 'project-drawings', component: ProjectDrawings },
          {
            path: 'drawings/:drwId',
            name: 'project-drawing-detail',
            component: DrawingDetail,
          },
          { path: 'designs', name: 'project-designs', component: ProjectDesigns },
          {
            path: 'designs/:dsnId',
            name: 'project-design-detail',
            component: DesignDetail,
          },
          { path: 'code', name: 'project-code', component: ProjectCode },
          { path: 'code/:repoId', name: 'project-repo-detail', component: RepoDetail },
          { path: 'code/:repoId/compare', name: 'project-repo-compare', component: CompareView },
          { path: 'code/:repoId/search', name: 'project-repo-search', component: CodeSearchView },
          { path: 'code/:repoId/releases', name: 'project-repo-releases', component: ReleaseList },
          { path: 'code/:repoId/pulls', name: 'project-repo-pulls', component: PrList },
          { path: 'code/:repoId/pulls/:prId', name: 'project-pr-detail', component: PrDetail },
          { path: 'gantt', name: 'project-gantt', component: ProjectGantt },
          { path: 'members', name: 'project-members', component: ProjectMembers },
          { path: 'activity', name: 'project-activity', component: ProjectActivity },
          { path: 'settings', name: 'project-settings', component: ProjectSettings },
        ],
      },
    ],
  },
  {
    path: '/:pathMatch(.*)*',
    redirect: '/',
  },
]

const router = createRouter({
  history: createWebHistory(),
  routes,
})

router.beforeEach(async (to) => {
  const auth = useAuthStore()
  const isPublic = to.matched.some((r) => r.meta?.public)

  if (!isPublic && !auth.isAuthenticated) {
    return { name: 'login', query: { redirect: to.fullPath } }
  }
  if (isPublic && auth.isAuthenticated && to.name !== undefined && to.name !== 'accept-invite') {
    return { name: 'workspace' }
  }

  // 整页刷新后异步恢复 user 和组织信息
  if (auth.isAuthenticated) {
    if (auth.user === null) {
      try { await auth.fetchMe() } catch { /* token 失效走下方兜底 */ }
    }
    if (auth.organizations.length === 0) {
      try { await auth.fetchOrganizations() } catch { /* 网络异常稍后重试 */ }
    }
  }

  if (to.meta?.requiresSuperAdmin && auth.user?.system_role !== 'super_admin') {
    return { name: 'workspace' }
  }
  return true
})

export default router
