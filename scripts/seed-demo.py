#!/usr/bin/env python3
"""
Worksy 演示数据种子脚本（可重入）。

跑法：
    python3 scripts/seed-demo.py [--api http://localhost:8080] [--admin boss/boss123]

会做的事：
  - 注册 6 个 demo 用户（已存在则跳过）
  - 创建 5 个项目（key 已存在则复用）
  - 给项目加成员
  - 为每个项目造 3 个迭代（已结束 / 进行中 / 计划中）
  - 灌 ~100 条工作项（需求/任务/Bug × 各状态各优先级）
  - 直接连 Postgres 调整 done 工作项的 updated_at，让燃尽图有真实曲线
  - 每个项目建一两个文档目录与文档
"""
from __future__ import annotations

import argparse
import datetime as dt
import json
import random
import subprocess
import sys
import urllib.error
import urllib.request
from typing import Any

random.seed(42)  # 让数据可重现


# ---------- 配置 ----------

API = "http://localhost:8080/api"
ADMIN = ("boss", "boss123")

USERS = [
    # (username, password, display_name, email)
    ("evan",    "evanpwd",    "PM 大叔",   "evan@worksy.local"),
    ("grace",   "gracepwd",   "产品 Grace", "grace@worksy.local"),
    ("alice",   "alicepwd",   "设计师 Alice", "alice@worksy.local"),
    ("bob",     "bobpwd",     "前端 Bob",   "bob@worksy.local"),
    ("charlie", "charliepwd", "后端 Charlie", "charlie@worksy.local"),
    ("diana",   "dianapwd",   "测试 Diana", "diana@worksy.local"),
    ("frank",   "frankpwd",   "移动端 Frank", "frank@worksy.local"),
]

# 项目定义：(key, name, description, [(username, role), ...])
PROJECTS = [
    ("FE",   "前端工程组",
     "Web 前端的所有项目协作",
     [("evan", "pm"), ("grace", "po"), ("alice", "dev"), ("bob", "dev"), ("diana", "qa")]),
    ("BE",   "后端工程组",
     "API、数据库、基础服务",
     [("evan", "pm"), ("grace", "po"), ("charlie", "dev"), ("diana", "qa")]),
    ("MOB",  "移动端",
     "iOS/Android 客户端",
     [("evan", "pm"), ("grace", "po"), ("frank", "dev"), ("alice", "dev"), ("diana", "qa")]),
    ("DSGN", "设计中台",
     "设计系统、组件库、设计稿评审",
     [("evan", "pm"), ("alice", "dev")]),
    ("OPS",  "运维平台",
     "部署、监控、日志、CI/CD",
     [("evan", "pm"), ("charlie", "dev"), ("diana", "qa")]),
]

# 每个项目的总 Epic：演示用，挂掉项目下所有 Story 形成层级
EPIC_TEMPLATES: dict[str, tuple[str, str]] = {
    # project_key: (epic_title, priority)
    "FE":   ("Worksy V1 → V2 演进", "p1"),
    "BE":   ("API 平台稳定性 + 多租户预留", "p1"),
    "MOB":  ("移动端 1.0 体验", "p1"),
    "DSGN": ("Worksy V2 设计系统建设", "p1"),
    "OPS":  ("Worksy 平台上云上线", "p1"),
}

# 各项目的工作项模板（type, title, priority, [可能的 extras]）
WORK_ITEM_TEMPLATES = {
    "FE": [
        ("story", "用户中心首页改版", "p1"),
        ("story", "工作台支持自定义卡片", "p2"),
        ("story", "暗色主题切换", "p2"),
        ("story", "国际化框架接入", "p3"),
        ("task", "拆分 Element Plus 按需加载", "p2"),
        ("task", "升级 Vite 到 5.x", "p3"),
        ("task", "重构 axios 拦截器", "p2"),
        ("task", "封装 SSE 客户端", "p1"),
        ("task", "整理路由权限矩阵", "p2"),
        ("task", "新增空状态插画组件", "p3"),
        ("task", "前端单元测试搭建", "p2"),
        ("task", "看板拖拽性能优化", "p2"),
        ("bug", "登录页 Safari 输入框样式异常", "p1"),
        ("bug", "甘特图日期跨年时显示错乱", "p1"),
        ("bug", "通知铃铛角标偶尔不同步", "p2"),
        ("bug", "暗色模式下表格分割线消失", "p2"),
        ("bug", "Markdown 编辑器粘贴图片报错", "p0"),
        ("bug", "iOS Safari 上 SSE 偶尔断流", "p1"),
    ],
    "BE": [
        ("story", "审计日志接口设计", "p1"),
        ("story", "组织管理 API（多租户预留）", "p2"),
        ("story", "工作项导入/导出 API", "p2"),
        ("story", "全文搜索接口", "p2"),
        ("task", "SeaORM 升级到 0.13", "p3"),
        ("task", "PostgreSQL tsvector 索引接入", "p2"),
        ("task", "Tokio 性能 profile", "p3"),
        ("task", "/dashboard/* 接口加缓存层", "p2"),
        ("task", "数据库连接池调参", "p2"),
        ("task", "邮件模板抽出到独立目录", "p3"),
        ("task", "Bcrypt cost 适配 Apple Silicon", "p3"),
        ("bug", "并发创建工作项时 seq 偶尔跳号", "p0"),
        ("bug", "JWT exp 时区计算错误", "p1"),
        ("bug", "软删项目后成员还能看到", "p1"),
        ("bug", "PATCH 文档时偶尔丢失 extras", "p2"),
    ],
    "MOB": [
        ("story", "App 上线流程", "p0"),
        ("story", "扫码登录", "p1"),
        ("story", "通知推送（APNs/FCM）", "p2"),
        ("task", "Expo SDK 升级到 55", "p2"),
        ("task", "首页性能优化（FPS > 55）", "p2"),
        ("task", "封装 SSE 长连接", "p1"),
        ("task", "暗色模式接入", "p3"),
        ("task", "iPad 适配", "p3"),
        ("bug", "夜间模式下登录按钮看不清", "p2"),
        ("bug", "Android 后台心跳超时", "p1"),
        ("bug", "iOS 拍照上传附件偶尔失败", "p1"),
    ],
    "DSGN": [
        ("story", "Worksy V2 设计系统", "p1"),
        ("story", "组件库 Figma 同步", "p2"),
        ("story", "图标库扩展（200 个新图标）", "p3"),
        ("task", "色板规范化（语义化变量）", "p2"),
        ("task", "字体规范文档", "p3"),
        ("task", "空状态插画 8 张", "p2"),
        ("task", "Loading 动效设计", "p3"),
        ("bug", "Figma 同步偶尔丢失图层", "p2"),
    ],
    "OPS": [
        ("story", "CI 流水线接入", "p1"),
        ("story", "Grafana 监控大盘", "p2"),
        ("story", "蓝绿部署方案", "p2"),
        ("task", "Docker 镜像瘦身（< 200MB）", "p2"),
        ("task", "Nginx 反代配置 + TLS 终止", "p2"),
        ("task", "日志按级别归档", "p3"),
        ("task", "数据库定时备份脚本", "p1"),
        ("bug", "K8s pod OOM 偶发", "p0"),
        ("bug", "证书续期脚本失败时无告警", "p1"),
    ],
}

STATUS_DISTRIBUTION = ["done"] * 40 + ["doing"] * 20 + ["reviewing"] * 15 + ["backlog"] * 25
BUG_SEVERITIES = ["blocker", "critical", "major", "minor", "trivial"]

# 每个项目的 demo 产品需求 (title, priority, content_md, target_status)
DEMO_REQUIREMENTS: dict[str, list[tuple[str, str, str, str]]] = {
    "FE": [
        ("用户中心改版 PRD", "p1",
         "## 背景\n用户中心首页信息密度过高，需重新设计...\n\n## 目标\n降低关键操作的视觉成本",
         "approved"),
        ("暗色主题切换", "p2",
         "## 背景\n持续办公场景下需要暗色主题支持...\n\n## 关键点\n- 主题持久化\n- 系统跟随",
         "reviewing"),
    ],
    "BE": [
        ("审计日志接口", "p1",
         "## 背景\n合规需要，所有写操作需可追溯\n\n## API\n`GET /audit-logs?actor=&action=&since=`",
         "approved"),
    ],
    "MOB": [
        ("扫码登录方案", "p1",
         "## 背景\n移动端需要快速登录入口\n\n## 流程\nWeb 端展示二维码 → 移动端扫码确认 → Web 端登录态生效",
         "draft"),
    ],
}

# 每个项目的 Wiki vision 页 demo 内容
DEMO_WIKI_VISION: dict[str, str] = {
    "FE":   "## 产品定位\n面向小团队的 Web 前端协作模块，以工程效率与设计一致性为核心",
    "BE":   "## 产品定位\nWorksy 后端 API 服务，提供敏捷协作的数据底座",
    "MOB":  "## 产品定位\nWorksy 移动端，聚焦看板查看与通知响应",
    "DSGN": "## 产品定位\nWorksy 设计中台，统一组件库与设计语言",
    "OPS":  "## 产品定位\nWorksy 平台运营，负责上线、监控与告警",
}

# 每个项目的 demo 测试用例：(title, priority, module, preconditions, [(action, expected), ...], postconditions)
DEMO_TEST_CASES: dict[str, list[tuple[str, str, str, str, list[tuple[str, str]], str]]] = {
    "FE": [
        ("用户中心改版-登录入口", "p1", "auth",
         "已注册账号 testuser",
         [
             ("访问 /login", "看到 Worksy logo + 登录表单"),
             ("输入正确账号密码", "进入工作台首页"),
         ],
         "退出登录"),
        ("暗色主题切换", "p2", "theme",
         "已登录",
         [
             ("点击右上角主题切换", "界面切换到暗色"),
             ("刷新页面", "主题持久化保持暗色"),
         ],
         "切回浅色主题"),
    ],
    "BE": [
        ("审计日志接口", "p1", "audit",
         "用户已登录,服务正常运行",
         [
             ("调用 GET /audit-logs?actor=1", "返回 actor=1 的所有审计记录"),
             ("传入分页参数", "返回分页数据"),
         ],
         "无"),
    ],
    "MOB": [
        ("扫码登录", "p1", "auth",
         "Web 端展示二维码,移动端已登录",
         [
             ("移动端扫描二维码", "看到确认对话框"),
             ("点击确认", "Web 端进入登录态"),
         ],
         "无"),
    ],
}


# ---------- HTTP / DB helpers ----------

def http(method: str, path: str, *, token: str | None = None, body: Any | None = None,
         query: dict[str, Any] | None = None) -> tuple[int, Any]:
    """统一 HTTP 调用，返回 (status_code, parsed_json_or_text)。"""
    url = API + path
    if query:
        from urllib.parse import urlencode
        url += "?" + urlencode(query)
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(url, method=method, data=data)
    if data is not None:
        req.add_header("Content-Type", "application/json")
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(req, timeout=15) as resp:
            raw = resp.read().decode()
            return resp.status, (json.loads(raw) if raw else None)
    except urllib.error.HTTPError as e:
        raw = e.read().decode()
        try:
            return e.code, json.loads(raw)
        except json.JSONDecodeError:
            return e.code, raw


def psql(sql: str) -> str:
    """通过 docker exec 跑一句 SQL，返回 stdout 字符串。"""
    res = subprocess.run(
        ["docker", "exec", "worksy-postgres", "psql", "-U", "worksy", "-d", "worksy",
         "-Atq", "-c", sql],
        capture_output=True, text=True, check=False,
    )
    if res.returncode != 0:
        print(f"  ⚠ SQL 错误：{res.stderr.strip()}")
    return res.stdout


def login(account: str, password: str) -> str:
    code, body = http("POST", "/auth/login",
                      body={"account": account, "password": password})
    if code != 200:
        raise RuntimeError(f"登录 {account} 失败: {code} {body}")
    return body["token"]


def register_or_skip(username: str, password: str, display_name: str, email: str) -> int:
    """注册用户；已存在则查 DB 拿到 id。"""
    code, body = http("POST", "/auth/register",
                      body={"username": username, "password": password,
                            "display_name": display_name, "email": email})
    if code == 200:
        return body["user"]["id"]
    if code == 409:
        uid = psql(f"SELECT id FROM users WHERE username='{username}'").strip()
        return int(uid)
    raise RuntimeError(f"注册 {username} 失败: {code} {body}")


# ---------- 业务步骤 ----------

def ensure_users(admin_token: str) -> dict[str, int]:
    print("=== 1) 注册 6 个 demo 用户 ===")
    user_ids: dict[str, int] = {}
    for u, pwd, dn, em in USERS:
        uid = register_or_skip(u, pwd, dn, em)
        user_ids[u] = uid
        print(f"  {u:8s} id={uid} ({dn})")
    # boss 自己也加进来方便后面查
    bid = psql("SELECT id FROM users WHERE username='boss'").strip()
    user_ids["boss"] = int(bid)
    return user_ids


def ensure_project(token: str, key: str, name: str, description: str) -> int:
    code, body = http("POST", "/projects", token=token,
                      body={"key": key, "name": name, "description": description})
    if code == 200:
        return body["id"]
    if code == 409:
        pid = psql(f"SELECT id FROM projects WHERE key='{key}'").strip()
        return int(pid)
    raise RuntimeError(f"创建项目 {key} 失败: {code} {body}")


def ensure_member(token: str, project_id: int, user_id: int, role: str) -> None:
    code, _ = http("POST", f"/projects/{project_id}/members", token=token,
                   body={"user_id": user_id, "role": role})
    if code not in (200, 409):
        print(f"  ⚠ 加成员 user={user_id} role={role} 到 project={project_id} 失败: {code}")


def ensure_epic(token: str, project_id: int, project_key: str) -> int | None:
    """
    确保项目里存在一个总 Epic（首个 type='epic' 的工作项）。
    已存在则返回其 id；否则按 EPIC_TEMPLATES 创建一个。
    """
    existing = psql(
        f"SELECT id FROM work_items WHERE project_id={project_id} "
        f"AND type='epic' AND deleted_at IS NULL ORDER BY id LIMIT 1"
    ).strip()
    if existing:
        return int(existing)
    tpl = EPIC_TEMPLATES.get(project_key)
    if not tpl:
        return None
    title, priority = tpl
    code, body = http(
        "POST", f"/projects/{project_id}/work-items", token=token,
        body={"type": "epic", "title": title, "priority": priority},
    )
    if code != 200:
        print(f"  ⚠ 创建 Epic [{project_key}] 失败: {code} {body}")
        return None
    print(f"  · 新建 Epic [{project_key}] id={body['id']} 「{title}」")
    return int(body["id"])


def attach_hierarchy(epic_id: int, project_id: int) -> tuple[int, int]:
    """
    把项目下所有未挂父的 story 挂到 epic；再把所有未挂父的 task/bug
    round-robin 挂到该项目的 story 上。返回 (stories_attached, tasks_attached)。
    """
    # 1) story → epic
    psql(
        f"UPDATE work_items SET parent_id={epic_id} "
        f"WHERE project_id={project_id} AND type='story' "
        f"AND parent_id IS NULL AND deleted_at IS NULL"
    )
    stories_raw = psql(
        f"SELECT id FROM work_items WHERE project_id={project_id} "
        f"AND type='story' AND deleted_at IS NULL ORDER BY id"
    ).strip()
    story_ids = [int(s) for s in stories_raw.split("\n") if s]

    items_raw = psql(
        f"SELECT id FROM work_items WHERE project_id={project_id} "
        f"AND type IN ('task','bug') AND parent_id IS NULL "
        f"AND deleted_at IS NULL ORDER BY id"
    ).strip()
    item_ids = [int(s) for s in items_raw.split("\n") if s]

    if story_ids and item_ids:
        # 2) task/bug → 轮询挂到 story
        for i, item_id in enumerate(item_ids):
            sid = story_ids[i % len(story_ids)]
            psql(f"UPDATE work_items SET parent_id={sid} WHERE id={item_id}")
    elif item_ids:
        # 没有 story 时，把 task/bug 直接挂到 epic
        for item_id in item_ids:
            psql(f"UPDATE work_items SET parent_id={epic_id} WHERE id={item_id}")

    return len(story_ids), len(item_ids)


def ensure_iterations(token: str, project_id: int, today: dt.date) -> list[tuple[int, dt.date, dt.date, str]]:
    """返回 [(iter_id, start, end, status), ...]"""
    spans = [
        # (label, status, start_offset, length_days)
        ("Sprint 1（已结束）", "closed",  -28, 14),
        ("Sprint 2（进行中）", "active",  -7,  14),
        ("Sprint 3（计划中）", "planned",  8,  14),
    ]
    out = []
    # 列已有迭代
    code, existing = http("GET", f"/projects/{project_id}/iterations", token=token)
    existing_names = {it["name"]: it for it in (existing or [])}
    for label, target_status, start_off, length in spans:
        start = today + dt.timedelta(days=start_off)
        end = start + dt.timedelta(days=length - 1)
        iter_id: int
        if label in existing_names:
            iter_id = existing_names[label]["id"]
        else:
            code, body = http("POST", f"/projects/{project_id}/iterations", token=token,
                              body={"name": label, "goal": f"演示用 {label}",
                                    "start_date": start.isoformat(),
                                    "end_date": end.isoformat()})
            if code != 200:
                print(f"  ⚠ 建迭代 {label} 失败: {code} {body}")
                continue
            iter_id = body["id"]
        # 把状态调到目标值（API 默认 planned，要改 active/closed）
        if target_status != "planned":
            http("PATCH", f"/iterations/{iter_id}", token=token,
                 body={"status": target_status})
        out.append((iter_id, start, end, target_status))
    return out


def seed_work_items(token: str, project_key: str, project_id: int,
                    iterations: list[tuple[int, dt.date, dt.date, str]],
                    user_ids: dict[str, int], member_usernames: list[str],
                    today: dt.date) -> list[int]:
    """灌工作项，返回新建的 work_item id 列表。"""
    # 跳过：如果项目里已有 >= 10 个工作项，认为已 seed 过
    code, existing = http("GET", f"/projects/{project_id}/work-items", token=token)
    if existing and len(existing) >= 10:
        print(f"  · {project_key}: 已有 {len(existing)} 个工作项，跳过 seed")
        return []

    templates = WORK_ITEM_TEMPLATES.get(project_key, [])
    candidate_assignees = [user_ids[u] for u in member_usernames if u in user_ids]
    created: list[int] = []

    for idx, (wi_type, title, priority) in enumerate(templates):
        # 落到哪个迭代
        iter_id, iter_start, iter_end, iter_status = random.choice(iterations)
        # 落到哪个状态
        status = random.choice(STATUS_DISTRIBUTION)
        # 已结束的迭代里更可能是 done
        if iter_status == "closed":
            status = random.choices(
                ["done", "reviewing", "doing", "backlog"],
                weights=[80, 10, 5, 5],
            )[0]
        elif iter_status == "planned":
            status = "backlog"
        assignee = random.choice(candidate_assignees) if candidate_assignees else None
        # 起止日：限制在迭代窗口内
        start_off = random.randint(0, max(0, (iter_end - iter_start).days - 2))
        length = random.randint(1, 5)
        sd = iter_start + dt.timedelta(days=start_off)
        dd = min(sd + dt.timedelta(days=length), iter_end)
        # 估时
        estimate = random.choice([2, 4, 8, 16])

        extras: dict[str, Any] = {}
        if wi_type == "bug":
            extras["severity"] = random.choice(BUG_SEVERITIES)
            extras["reproduce_steps"] = "1. 略\n2. 略\n3. 期望/实际: 略"

        body = {
            "type": wi_type,
            "title": title,
            "description": f"## 背景\n\n演示用例 {idx + 1}\n\n## 细节\n\n（略）",
            "priority": priority,
            "assignee_id": assignee,
            "iteration_id": iter_id,
            "estimate_hours": estimate,
            "start_date": sd.isoformat(),
            "due_date": dd.isoformat(),
            "extras": extras,
        }
        code, resp = http("POST", f"/projects/{project_id}/work-items",
                          token=token, body=body)
        if code != 200:
            print(f"  ⚠ 建工作项 {title} 失败: {code} {resp}")
            continue
        wi_id = resp["id"]
        created.append(wi_id)
        if status != "backlog":
            http("PATCH", f"/work-items/{wi_id}", token=token,
                 body={"status": status})

    print(f"  · {project_key}: 新建 {len(created)} 个工作项")
    return created


def shift_done_updated_at(project_id: int):
    """把 done 状态工作项的 updated_at 散到迭代周期里，让燃尽线有真实下降。"""
    # 用 SQL 一把搞定：把 done 的 updated_at 散到 iteration_start ~ iteration_end 之间
    sql = f"""
    UPDATE work_items wi
       SET updated_at = it.start_date::timestamptz + (random() * (it.end_date - it.start_date) * INTERVAL '1 day')
      FROM iterations it
     WHERE wi.iteration_id = it.id
       AND wi.project_id = {project_id}
       AND wi.status = 'done';
    """
    psql(sql)


def ensure_requirement(token: str, project_id: int, project_key: str,
                       title: str, priority: str, content: str,
                       target_status: str) -> None:
    """创建一条产品需求，并按目标状态推进流转链；同名已存在则跳过。"""
    # 幂等检查：列出当前需求，若标题相同则跳过
    code, existing = http("GET", f"/projects/{project_id}/requirements", token=token)
    if code == 200 and existing:
        if any(r.get("title") == title for r in existing):
            print(f"  ⏩ requirement '{title}' 已存在，跳过")
            return

    # 1) 先建草稿
    code, body = http("POST", f"/projects/{project_id}/requirements", token=token,
                      body={"title": title, "content": content, "priority": priority})
    if code != 200:
        print(f"  ⚠ create requirement '{title}' failed: {code} {body}")
        return
    req_id = body["id"]
    req_key = body.get("key", f"{project_key}-REQ-?")
    print(f"  ✓ requirement {req_key} 已创建 (draft)")

    # 2) 按目标状态走流转链
    if target_status in ("reviewing", "approved", "archived"):
        http("POST", f"/requirements/{req_id}/submit", token=token, body={})
    if target_status in ("approved", "archived"):
        http("POST", f"/requirements/{req_id}/approve", token=token, body={})
    if target_status == "archived":
        http("POST", f"/requirements/{req_id}/archive", token=token, body={})


def ensure_wiki_vision(token: str, project_id: int, content: str) -> None:
    """触发 wiki 页面 lazy-init，并写入 vision 页内容。"""
    # GET 触发 5 个默认页的懒初始化
    http("GET", f"/projects/{project_id}/wiki/pages", token=token)
    # PATCH vision 页
    code, body = http("PATCH", f"/projects/{project_id}/wiki/pages/vision",
                      token=token, body={"content": content})
    if code == 200:
        print(f"  ✓ wiki vision 已写入")
    else:
        print(f"  ⚠ wiki vision 写入失败: {code} {body}")


def ensure_test_case(token: str, project_id: int, project_key: str,
                     title: str, priority: str, module: str,
                     preconditions: str, steps: list[tuple[str, str]],
                     postconditions: str) -> dict | None:
    """创建一条测试用例；同名已存在则跳过并返回 None。"""
    code, existing = http("GET", f"/projects/{project_id}/test-cases", token=token)
    if code == 200 and isinstance(existing, list):
        if any(tc.get("title") == title for tc in existing):
            print(f"  ⏩ test_case '{title}' 已存在,跳过")
            return None

    steps_payload = [{"action": a, "expected": e} for (a, e) in steps]
    code, resp = http("POST", f"/projects/{project_id}/test-cases", token=token, body={
        "title": title,
        "priority": priority,
        "module": module,
        "preconditions": preconditions,
        "steps": steps_payload,
        "postconditions": postconditions if postconditions != "无" else None,
    })
    if code != 200:
        print(f"  ⚠ test_case '{title}' 创建失败: {code} {resp}")
        return None
    print(f"  ✓ test_case {resp['key']} 已创建")
    return resp


def ensure_test_runs_and_bug(token: str, project_id: int, project_key: str,
                             tc: dict | None) -> None:
    """对一条用例：跑 1 次 pass + 1 次 fail，从 fail 创建 Bug，并把 Bug 推到 fixed。"""
    if tc is None:
        return

    # 1) pass run
    code, _ = http("POST", f"/test-cases/{tc['id']}/runs", token=token, body={
        "result": "pass", "note": "首次冒烟通过", "duration_ms": 1200,
    })
    if code != 200:
        print(f"  ⚠ pass run for {tc['key']} 失败: {code}")
        return

    # 2) fail run
    code, fail_run = http("POST", f"/test-cases/{tc['id']}/runs", token=token, body={
        "result": "fail", "note": "step 2 未通过", "duration_ms": 2400,
    })
    if code != 200:
        print(f"  ⚠ fail run for {tc['key']} 失败: {code} {fail_run}")
        return
    print(f"  ✓ run pass + fail 已建 (case {tc['key']})")

    # 3) Bug from fail run
    code, bug = http("POST", f"/test-runs/{fail_run['id']}/create-bug", token=token, body={
        "severity": "major", "environment": "staging",
    })
    if code != 200:
        print(f"  ⚠ Bug from run {fail_run['id']} 失败: {code} {bug}")
        return
    bug_id = bug["bug_id"]
    bug_key = bug["bug_key"]
    print(f"  ✓ Bug {bug_key} (id={bug_id}) 已从 run #{fail_run['id']} 创建,bug_status=open")

    # 4) walk: assign → fix
    for action in ("assign", "fix"):
        code, resp = http("POST", f"/work-items/{bug_id}/bug/transition",
                          token=token, body={"action": action})
        if code != 200:
            print(f"  ⚠ Bug {bug_key} {action} 失败: {code} {resp}")
            return
    print(f"  ✓ Bug {bug_key} 状态机已推到 fixed (assign → fix)")


def seed_documents(token: str, project_id: int, project_key: str):
    code, existing = http("GET", f"/projects/{project_id}/documents", token=token)
    if existing and len(existing) >= 2:
        return  # 已有文档，跳过
    code, folder = http("POST", f"/projects/{project_id}/documents", token=token,
                        body={"title": "需求文档", "kind": "folder"})
    if code != 200:
        return
    f_id = folder["id"]
    docs = [
        ("项目介绍",
         f"# {project_key} 项目\n\n## 目标\n\n以演示数据填满工作台，验证看板/甘特/燃尽的视觉效果。\n\n## 范围\n\n本季度交付 MVP。"),
        ("V1 需求清单",
         "# V1 需求清单\n\n## 必做\n\n- [ ] 登录\n- [ ] 工作台\n- [ ] 看板\n\n## 可选\n\n- [ ] 暗色模式\n- [ ] 移动端"),
        ("评审纪要",
         "# 评审纪要\n\n## 2026-05-15\n\n- 决定先做 MVP\n- 暗色模式 P2\n\n## 2026-05-20\n\n- MVP 验收通过"),
    ]
    for title, content in docs:
        http("POST", f"/projects/{project_id}/documents", token=token,
             body={"title": title, "kind": "doc", "parent_id": f_id, "content": content})


# ---------- 主流程 ----------

def main():
    global API
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--api", default=API)
    args = parser.parse_args()
    API = args.api.rstrip("/")
    if not API.endswith("/api"):
        API += "/api"

    # 等后端就绪
    code, body = http("GET", "/health")
    if code != 200:
        print(f"后端没启起来 ({API})，跑前请确认 cargo run 在跑")
        sys.exit(1)
    print(f"✓ 后端就绪 @ {API}\n")

    admin_token = login(*ADMIN)
    user_ids = ensure_users(admin_token)

    today = dt.date.today()
    total_wi = 0

    print("\n=== 2) 项目 + 成员 + 迭代 + 工作项 ===")
    for key, name, desc, members in PROJECTS:
        print(f"\n  [{key}] {name}")
        pid = ensure_project(admin_token, key, name, desc)
        for username, role in members:
            ensure_member(admin_token, pid, user_ids[username], role)
        iters = ensure_iterations(admin_token, pid, today)
        member_names = ["boss"] + [u for u, _ in members]
        created = seed_work_items(admin_token, key, pid, iters, user_ids,
                                  member_names, today)
        total_wi += len(created)
        shift_done_updated_at(pid)
        seed_documents(admin_token, pid, key)

        # iter/1 demo: 产品需求
        for title, priority, content, target_status in DEMO_REQUIREMENTS.get(key, []):
            ensure_requirement(admin_token, pid, key, title, priority, content, target_status)

        # iter/1 demo: Wiki vision
        if key in DEMO_WIKI_VISION:
            ensure_wiki_vision(admin_token, pid, DEMO_WIKI_VISION[key])

        # iter/2 demo: 测试用例 + run + Bug 状态机演示
        for tc_tuple in DEMO_TEST_CASES.get(key, []):
            tc = ensure_test_case(admin_token, pid, key, *tc_tuple)
            ensure_test_runs_and_bug(admin_token, pid, key, tc)
        # P3 概念归并后：epic 已不再使用，story 直接归属 iteration（iteration_id）。
        # seed 工作项时若指定 iteration_id 会自动落到对应迭代；这里不再 attach_hierarchy。
        # ensure_epic / attach_hierarchy 函数保留供历史参考，但不再调用。
        _ = ensure_epic  # silence unused warning
        _ = attach_hierarchy  # silence unused warning

    print("\n=== 3) 完成 ===")
    # 汇总
    stats = psql("""
        SELECT
            (SELECT COUNT(*) FROM users WHERE deleted_at IS NULL),
            (SELECT COUNT(*) FROM projects WHERE deleted_at IS NULL),
            (SELECT COUNT(*) FROM project_members),
            (SELECT COUNT(*) FROM iterations),
            (SELECT COUNT(*) FROM work_items WHERE deleted_at IS NULL),
            (SELECT COUNT(*) FROM documents WHERE deleted_at IS NULL),
            (SELECT COUNT(*) FROM notifications),
            (SELECT COUNT(*) FROM outbound_emails);
    """).strip()
    if stats:
        u, p, m, it, wi, d, n, e = stats.split("|")
        print(f"\n  数据库统计：")
        print(f"    用户={u}  项目={p}  成员关系={m}  迭代={it}")
        print(f"    工作项={wi}  文档={d}  通知={n}  待发邮件={e}")
        print(f"\n  本次新增工作项：{total_wi}")
    print("\n刷新浏览器看看效果吧 🎉")


if __name__ == "__main__":
    main()
