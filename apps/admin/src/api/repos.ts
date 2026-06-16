import client from './client'

export interface RepoListItem {
  id: number
  project_id: number
  slug: string
  name: string
  description: string | null
  default_branch: string
  created_by: number
  created_at: string
  updated_at: string
  /** 默认分支最后提交（仅列表接口返回） */
  last_commit?: EntryLastCommit | null
}

export interface BranchItem {
  name: string
  is_default: boolean
  target_sha: string | null
}

export interface TagItem {
  name: string
  target_sha: string
  short_sha: string
  message: string | null
  tagged_at: string | null
}
/** 仓库标签列表（轻量+annotated），按名排序 */
export async function listTags(repoId: number): Promise<TagItem[]> {
  const { data } = await client.get<TagItem[]>(`/repos/${repoId}/tags`)
  return data
}

export interface BranchesResp {
  default_branch: string
  branches: BranchItem[]
}

/** git 身份解析后的 Worksy 用户（后端 enrich，匹配不上为 null） */
export interface ResolvedUser {
  id: number
  username: string
  display_name: string
  avatar_url: string | null
}

export interface CommitItem {
  sha: string
  short_sha: string
  message: string
  summary: string
  author_name: string
  author_email: string
  committed_at: string
  parent_count: number
  author_user: ResolvedUser | null
  stats: DiffStats | null
}

export interface CommitPage {
  ref: string
  page: number
  per_page: number
  has_more: boolean
  commits: CommitItem[]
}

export interface DiffLine {
  origin: '+' | '-' | ' '
  old_lineno: number | null
  new_lineno: number | null
  content: string
}

export interface DiffHunk {
  header: string
  lines: DiffLine[]
}

export interface FileDiff {
  old_path: string | null
  new_path: string | null
  status: 'A' | 'M' | 'D' | 'R' | 'C'
  is_binary: boolean
  truncated: boolean
  hunks: DiffHunk[]
}

export interface DiffStats {
  files_changed: number
  insertions: number
  deletions: number
}

export interface CommitDetail {
  sha: string
  short_sha: string
  message: string
  author_name: string
  author_email: string
  committed_at: string
  parents: string[]
  stats: DiffStats
  files: FileDiff[]
  author_user: ResolvedUser | null
}

export interface CompareResult {
  base: string
  head: string
  merge_base_sha: string
  stats: DiffStats
  files: FileDiff[]
}
/** 比较任意两点 base..head（三点 diff） */
export async function compareRefs(
  repoId: number,
  base: string,
  head: string,
): Promise<CompareResult> {
  const { data } = await client.get<CompareResult>(`/repos/${repoId}/compare`, {
    params: { base, head },
  })
  return data
}

export interface TreeEntry {
  name: string
  path: string
  type: 'dir' | 'file'
  oid: string
  mode: number
}

export interface TreeResp {
  ref: string
  path: string
  entries: TreeEntry[]
}

export interface EntryLastCommit {
  short_sha: string
  summary: string
  committed_at: string
  author_name: string
  author_user: ResolvedUser | null
}
export interface TreeEntryRich extends TreeEntry {
  last_commit: EntryLastCommit | null
}
export interface TreeRichResp {
  ref: string
  path: string
  entries: TreeEntryRich[]
}
/** 目录列表 + 每行最后提交（仿 GitHub 文件列表） */
export async function getTreeRich(
  repoId: number,
  params: { ref?: string; path?: string } = {},
): Promise<TreeRichResp> {
  const { data } = await client.get<TreeRichResp>(`/repos/${repoId}/tree-rich`, { params })
  return data
}

export interface BlobContent {
  path: string
  size: number
  is_binary: boolean
  too_large: boolean
  content: string | null
}

// 仓库列表（M1 已提供 GET /projects/:id/repos）
export async function listRepos(projectId: number): Promise<RepoListItem[]> {
  const { data } = await client.get<RepoListItem[]>(`/projects/${projectId}/repos`)
  return data
}
export async function getRepo(repoId: number): Promise<RepoListItem> {
  const { data } = await client.get<RepoListItem>(`/repos/${repoId}`)
  return data
}

/** 网页建分支（owner/pm/dev）。from 缺省用默认分支。返回新分支 sha。 */
export async function createBranch(
  repoId: number,
  name: string,
  from?: string,
): Promise<{ name: string; sha: string }> {
  const { data } = await client.post<{ name: string; sha: string }>(
    `/repos/${repoId}/branches`,
    { name, from },
  )
  return data
}

/** 网页删分支（owner/pm/dev，禁删默认分支）。分支名走 ?ref= 传（含斜杠安全）。 */
export async function deleteBranch(repoId: number, name: string): Promise<void> {
  await client.delete(`/repos/${repoId}/branches`, { params: { ref: name } })
}

export interface RepoOverview {
  branch_count: number
  tag_count: number
  commit_count: number
  commit_count_capped: boolean
  last_commit: EntryLastCommit | null
}
/** 仓库统计概览（分支/标签/提交数 + 最后提交） */
export async function getRepoOverview(repoId: number): Promise<RepoOverview> {
  const { data } = await client.get<RepoOverview>(`/repos/${repoId}/overview`)
  return data
}

export interface LanguageStat {
  lang: string
  bytes: number
  percent: number
}
/** 仓库语言占比（按字节聚合，降序） */
export async function getLanguages(repoId: number, ref?: string): Promise<LanguageStat[]> {
  const { data } = await client.get<LanguageStat[]>(`/repos/${repoId}/languages`, {
    params: ref ? { ref } : {},
  })
  return data
}

export interface Contributor {
  author_name: string
  author_email: string
  author_user: ResolvedUser | null
  commits: number
}
/** 仓库贡献者（按提交数降序） */
export async function getContributors(repoId: number): Promise<Contributor[]> {
  const { data } = await client.get<Contributor[]>(`/repos/${repoId}/contributors`)
  return data
}

export interface RepoReadme {
  path: string
  content: string
}
/** 根目录 README（大小写不敏感，优先 .md）；无则 null */
export async function getReadme(repoId: number, ref?: string): Promise<RepoReadme | null> {
  const { data } = await client.get<RepoReadme | null>(`/repos/${repoId}/readme`, {
    params: ref ? { ref } : {},
  })
  return data
}

export interface CreateRepoPayload {
  slug: string
  name: string
  description?: string
  default_branch?: string
}
/** 新建仓库（owner/pm/dev）：后端 git init --bare 并落库 */
export async function createRepo(
  projectId: number,
  payload: CreateRepoPayload,
): Promise<RepoListItem> {
  const { data } = await client.post<RepoListItem>(`/projects/${projectId}/repos`, payload)
  return data
}

export interface UpdateRepoPayload {
  name?: string
  description?: string
  default_branch?: string
}
/** 改仓库元数据（名称/描述/默认分支） */
export async function updateRepo(
  repoId: number,
  payload: UpdateRepoPayload,
): Promise<RepoListItem> {
  const { data } = await client.patch<RepoListItem>(`/repos/${repoId}`, payload)
  return data
}

/** 删除仓库（软删，owner/pm/dev） */
export async function deleteRepo(repoId: number): Promise<void> {
  await client.delete(`/repos/${repoId}`)
}

export interface ImportRepoPayload {
  url: string
  slug: string
  name?: string
  description?: string
}
/** 从外部 http/https URL 克隆导入为裸仓库（owner/pm/dev） */
export async function importRepo(
  projectId: number,
  payload: ImportRepoPayload,
): Promise<RepoListItem> {
  const { data } = await client.post<RepoListItem>(`/projects/${projectId}/repos/import`, payload)
  return data
}

// 浏览（M2）
export async function listBranches(repoId: number): Promise<BranchesResp> {
  const { data } = await client.get<BranchesResp>(`/repos/${repoId}/branches`)
  return data
}
export async function listCommits(
  repoId: number,
  params: { ref?: string; page?: number } = {},
): Promise<CommitPage> {
  const { data } = await client.get<CommitPage>(`/repos/${repoId}/commits`, { params })
  return data
}
export async function getCommit(repoId: number, sha: string): Promise<CommitDetail> {
  const { data } = await client.get<CommitDetail>(`/repos/${repoId}/commits/${sha}`)
  return data
}

/** 单文件历史：只含改动过该 path 的提交（分页，结构同 commits） */
export async function getFileHistory(
  repoId: number,
  params: { ref?: string; path: string; page?: number },
): Promise<CommitPage> {
  const { data } = await client.get<CommitPage>(`/repos/${repoId}/file-history`, { params })
  return data
}
export async function getTree(
  repoId: number,
  params: { ref?: string; path?: string } = {},
): Promise<TreeResp> {
  const { data } = await client.get<TreeResp>(`/repos/${repoId}/tree`, { params })
  return data
}

export interface FileList {
  ref: string
  paths: string[]
  truncated: boolean
}
/** 仓库全部文件路径（递归，封顶 5000），供前端文件名模糊查找 */
export async function listFiles(repoId: number, ref?: string): Promise<FileList> {
  const { data } = await client.get<FileList>(`/repos/${repoId}/files`, {
    params: ref ? { ref } : {},
  })
  return data
}
export async function getBlob(
  repoId: number,
  params: { ref?: string; path: string },
): Promise<BlobContent> {
  const { data } = await client.get<BlobContent>(`/repos/${repoId}/blob`, { params })
  return data
}

export interface BlameLine {
  line_no: number
  content: string
  commit_sha: string
  short_sha: string
  author_name: string
  committed_at: string
}
export interface BlameResult {
  path: string
  ref: string
  too_large: boolean
  lines: BlameLine[]
}
/** 文件逐行 blame（超 5MB/二进制 too_large=true） */
export async function getBlame(
  repoId: number,
  params: { ref?: string; path: string },
): Promise<BlameResult> {
  const { data } = await client.get<BlameResult>(`/repos/${repoId}/blame`, { params })
  return data
}
/** 原始下载链接：经 axios client 拉 blob（自动带 Bearer），转成 object URL 触发下载。 */
export async function fetchRawBlobObjectUrl(
  repoId: number,
  ref: string,
  path: string,
): Promise<string> {
  const { data } = await client.get<Blob>(`/repos/${repoId}/blob`, {
    params: { ref, path, raw: 1 },
    responseType: 'blob',
  })
  return URL.createObjectURL(data)
}

// ============ 工作项关联提交反查（iter/7 M3） ============

export interface LinkedCommit {
  repo_id: number
  repo_slug: string
  commit_sha: string
  short_sha: string
  message: string
  summary: string
  author_name: string
  committed_at: string | null
  linked_at: string
}

export async function listWorkItemCommits(workItemId: number): Promise<LinkedCommit[]> {
  const { data } = await client.get<LinkedCommit[]>(`/work-items/${workItemId}/commits`)
  return data
}

// ── iter/17 仓库订阅 watch ──────────────────────────────
export interface WatchStatus {
  watching: boolean
  count: number
}

export async function getWatchStatus(repoId: number): Promise<WatchStatus> {
  const { data } = await client.get<WatchStatus>(`/repos/${repoId}/watch`)
  return data
}

export async function watchRepo(repoId: number): Promise<WatchStatus> {
  const { data } = await client.post<WatchStatus>(`/repos/${repoId}/watch`)
  return data
}

export async function unwatchRepo(repoId: number): Promise<WatchStatus> {
  const { data } = await client.delete<WatchStatus>(`/repos/${repoId}/watch`)
  return data
}

// ── iter/17 单仓代码搜索（git grep）─────────────────────
export interface CodeGrepLine {
  line_no: number
  text: string
}
export interface CodeGrepFile {
  path: string
  lines: CodeGrepLine[]
}
export interface CodeGrepResult {
  ref: string
  query: string
  files: CodeGrepFile[]
  total_lines: number
  truncated: boolean
}

export async function codeSearch(
  repoId: number,
  q: string,
  ref?: string,
): Promise<CodeGrepResult> {
  const { data } = await client.get<CodeGrepResult>(`/repos/${repoId}/search`, {
    params: { q, ref },
  })
  return data
}
