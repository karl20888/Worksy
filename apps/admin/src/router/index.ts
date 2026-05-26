import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'
import { useAuthStore } from '@/stores/auth'

const routes: RouteRecordRaw[] = [
  {
    path: '/auth',
    component: () => import('@/layouts/AuthLayout.vue'),
    meta: { public: true },
    children: [
      { path: '', redirect: '/auth/login' },
      {
        path: 'login',
        name: 'login',
        component: () => import('@/views/auth/Login.vue'),
      },
      {
        path: 'register',
        name: 'register',
        component: () => import('@/views/auth/Register.vue'),
      },
    ],
  },
  {
    path: '/',
    component: () => import('@/layouts/DefaultLayout.vue'),
    children: [
      {
        path: '',
        name: 'workspace',
        component: () => import('@/views/workspace/Index.vue'),
      },
      {
        path: 'projects',
        name: 'projects',
        component: () => import('@/views/project/ProjectList.vue'),
      },
      {
        path: 'work-items/:id',
        name: 'work-item-page',
        component: () => import('@/views/WorkItemPage.vue'),
      },
      {
        path: 'dashboard',
        component: () => import('@/views/dashboard/DashboardLayout.vue'),
        children: [
          { path: '', redirect: { name: 'dashboard-overview' } },
          {
            path: 'overview',
            name: 'dashboard-overview',
            component: () => import('@/views/dashboard/BossOverview.vue'),
          },
          {
            path: 'gantt',
            name: 'dashboard-gantt',
            component: () => import('@/views/dashboard/BossGantt.vue'),
          },
          {
            path: 'burndown',
            name: 'dashboard-burndown',
            component: () => import('@/views/dashboard/BurndownView.vue'),
          },
          {
            path: 'velocity',
            name: 'dashboard-velocity',
            component: () => import('@/views/dashboard/VelocityView.vue'),
          },
          {
            path: 'audit',
            name: 'dashboard-audit',
            component: () => import('@/views/dashboard/AuditOverview.vue'),
          },
          {
            path: 'mail',
            name: 'dashboard-mail',
            component: () => import('@/views/dashboard/MailQueue.vue'),
          },
        ],
      },
      {
        path: 'projects/:id',
        component: () => import('@/views/project/ProjectLayout.vue'),
        children: [
          { path: '', redirect: { name: 'project-overview' } },
          {
            path: 'overview',
            name: 'project-overview',
            component: () => import('@/views/project/ProjectOverview.vue'),
          },
          {
            path: 'board',
            name: 'project-board',
            component: () => import('@/views/project/ProjectBoard.vue'),
          },
          {
            path: 'list',
            name: 'project-list',
            component: () => import('@/views/project/ProjectWorkItems.vue'),
          },
          {
            path: 'requirements',
            name: 'project-requirements',
            component: () => import('@/views/project/ProjectRequirements.vue'),
          },
          {
            path: 'requirements/:reqId',
            name: 'project-requirement-detail',
            component: () => import('@/views/project/RequirementDetail.vue'),
            props: true,
          },
          {
            path: 'iterations',
            name: 'project-iterations',
            component: () => import('@/views/project/ProjectIterations.vue'),
          },
          {
            path: 'test-cases',
            name: 'project-test-cases',
            component: () => import('@/views/project/ProjectTestCases.vue'),
          },
          {
            path: 'test-cases/:tcId',
            name: 'project-test-case-detail',
            component: () => import('@/views/project/TestCaseDetail.vue'),
            props: true,
          },
          {
            path: 'test-runs',
            name: 'project-test-runs',
            component: () => import('@/views/project/ProjectTestRuns.vue'),
          },
          {
            path: 'docs',
            name: 'project-docs',
            component: () => import('@/views/project/ProjectDocs.vue'),
          },
          {
            path: 'wiki',
            name: 'project-wiki',
            redirect: (to) => ({ name: 'project-wiki-page', params: { ...to.params, slug: 'vision' } }),
          },
          {
            path: 'wiki/:slug',
            name: 'project-wiki-page',
            component: () => import('@/views/project/ProjectWiki.vue'),
            props: true,
          },
          {
            path: 'drawings',
            name: 'project-drawings',
            component: () => import('@/views/project/ProjectDrawings.vue'),
          },
          {
            path: 'drawings/:drwId',
            name: 'project-drawing-detail',
            component: () => import('@/views/project/DrawingDetail.vue'),
            props: true,
          },
          {
            path: 'gantt',
            name: 'project-gantt',
            component: () => import('@/views/project/ProjectGantt.vue'),
          },
          {
            path: 'members',
            name: 'project-members',
            component: () => import('@/views/project/ProjectMembers.vue'),
          },
          {
            path: 'activity',
            name: 'project-activity',
            component: () => import('@/views/project/ProjectActivity.vue'),
          },
          {
            path: 'settings',
            name: 'project-settings',
            component: () => import('@/views/project/ProjectSettings.vue'),
          },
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
  if (isPublic && auth.isAuthenticated && to.name !== undefined) {
    return { name: 'workspace' }
  }
  return true
})

export default router
