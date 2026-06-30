import client from './client'

export interface RoleDefinition {
  id: number
  org_id: number
  name: string
  description: string
  is_default: boolean
  permissions: string[]
  created_at: string
  updated_at: string
}

export async function listRoleDefinitions(): Promise<RoleDefinition[]> {
  const { data } = await client.get('/admin/role-definitions')
  return data
}

export async function createRoleDefinition(input: {
  name: string
  description?: string
  permissions: string[]
}): Promise<RoleDefinition> {
  const { data } = await client.post('/admin/role-definitions', input)
  return data
}

export async function updateRoleDefinition(
  id: number,
  input: {
    name?: string
    description?: string
    permissions?: string[]
  },
): Promise<RoleDefinition> {
  const { data } = await client.patch(`/admin/role-definitions/${id}`, input)
  return data
}

export async function deleteRoleDefinition(id: number): Promise<void> {
  await client.delete(`/admin/role-definitions/${id}`)
}

/**
 * 权限点分组（用于 UI 渲染），与后端 role_definition::perms 对齐。
 * 共 10 组 41 个权限点。
 */
export const PERMISSION_GROUPS = [
  {
    key: 'project',
    label: '项目管理',
    perms: [
      'project.edit',
      'project.archive',
      'project.manage_members',
      'project.manage_roles',
    ],
  },
  {
    key: 'work_item',
    label: '工作项',
    perms: [
      'work_item.create_story',
      'work_item.create_task',
      'work_item.create_bug',
      'work_item.edit',
      'work_item.delete',
      'work_item.transition',
      'work_item.review',
    ],
  },
  {
    key: 'iteration',
    label: '迭代',
    perms: ['iteration.create', 'iteration.edit', 'iteration.delete'],
  },
  {
    key: 'document',
    label: '文档',
    perms: [
      'document.create',
      'document.edit',
      'document.delete',
      'document.manage',
    ],
  },
  {
    key: 'test_case',
    label: '测试用例',
    perms: [
      'test_case.create',
      'test_case.edit',
      'test_case.delete',
      'test_case.review',
    ],
  },
  {
    key: 'drawing',
    label: '画板',
    perms: ['drawing.create', 'drawing.edit', 'drawing.delete'],
  },
  {
    key: 'design',
    label: '设计',
    perms: [
      'design.create',
      'design.edit',
      'design.delete',
      'design.ai_access',
    ],
  },
  {
    key: 'repo',
    label: '代码仓库',
    perms: [
      'repo.create',
      'repo.manage',
      'repo.push',
      'repo.create_pr',
      'repo.review_pr',
      'repo.merge_pr',
      'repo.manage_branches',
      'repo.create_release',
    ],
  },
  {
    key: 'comment',
    label: '评论',
    perms: ['comment.create', 'comment.manage'],
  },
  {
    key: 'attachment',
    label: '附件',
    perms: ['attachment.upload', 'attachment.delete'],
  },
]

/**
 * 所有权限点 key → 中文标签，与后端 perms::all() 对齐。
 */
export const PERMISSION_LABELS: Record<string, string> = {
  'project.edit': '编辑项目信息',
  'project.archive': '归档/删除项目',
  'project.manage_members': '管理成员',
  'project.manage_roles': '配置角色权限',
  'work_item.create_story': '创建需求',
  'work_item.create_task': '创建任务',
  'work_item.create_bug': '创建缺陷',
  'work_item.edit': '编辑工作项',
  'work_item.delete': '删除工作项',
  'work_item.transition': '流转状态',
  'work_item.review': '评审工作项',
  'iteration.create': '创建迭代',
  'iteration.edit': '编辑迭代',
  'iteration.delete': '删除迭代',
  'document.create': '创建文档',
  'document.edit': '编辑文档',
  'document.delete': '删除文档',
  'document.manage': '管理文档库',
  'test_case.create': '创建测试用例',
  'test_case.edit': '编辑测试用例',
  'test_case.delete': '删除测试用例',
  'test_case.review': '评审测试用例',
  'drawing.create': '创建画板',
  'drawing.edit': '编辑画板',
  'drawing.delete': '删除画板',
  'design.create': '创建设计稿',
  'design.edit': '编辑设计稿',
  'design.delete': '删除设计稿',
  'design.ai_access': 'AI 设计',
  'repo.create': '创建仓库',
  'repo.manage': '管理仓库设置',
  'repo.push': '推送代码',
  'repo.create_pr': '创建 PR',
  'repo.review_pr': '评审 PR',
  'repo.merge_pr': '合并 PR',
  'repo.manage_branches': '管理分支保护',
  'repo.create_release': '发布版本',
  'comment.create': '发表评论',
  'comment.manage': '管理/删除评论',
  'attachment.upload': '上传附件',
  'attachment.delete': '删除附件',
}
