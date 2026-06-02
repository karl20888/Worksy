import { useCallback, useEffect, useRef, useState } from 'react'
import { Excalidraw, exportToBlob, CaptureUpdateAction } from '@excalidraw/excalidraw'
import '@excalidraw/excalidraw/index.css' // 0.18 ESM-only：样式不再自动注入，须显式 import
import { fetchDrawing, getDrawingId, patchDrawing } from './api'

type ParentToChild =
  | { type: 'export-thumbnail' }
  | { type: 'set-readonly'; readonly: boolean }
  | {
      type: 'load-revision'
      json: {
        elements?: unknown[]
        appState?: Record<string, unknown>
        files?: Record<string, unknown>
      }
    }

type ChildToParent =
  | { type: 'ready' }
  | { type: 'drawing-changed'; json: unknown }
  | { type: 'drawing-saved'; ok: boolean }
  | { type: 'drawing-thumbnail'; pngBase64: string }

function postToParent(msg: ChildToParent) {
  if (window.parent !== window) {
    window.parent.postMessage(msg, window.location.origin)
  }
}

export default function App() {
  const [initialData, setInitialData] = useState<{
    elements: unknown[]
    appState: Record<string, unknown>
    files: Record<string, unknown>
  } | null>(null)
  const [error, setError] = useState<string | null>(null)
  // ExcalidrawImperativeAPI 类型在 0.17 通过 callback 注入;我们 weak-type 即可
  const apiRef = useRef<unknown>(null)
  const drwIdRef = useRef<number>(getDrawingId())
  const saveTimerRef = useRef<number | null>(null)
  const [readonly, setReadonly] = useState(false)

  // 1) Boot: fetch drawing -> initialData
  useEffect(() => {
    const id = drwIdRef.current
    if (!id) {
      setError('缺少 id 参数')
      return
    }
    fetchDrawing(id)
      .then((d) => {
        const c = d.content_json ?? {}
        // 剔除 collaborators：Excalidraw 运行时它是 Map，被 JSON 持久化后成了普通 {}，
        // 再喂回 initialData 会让内部 UserList 对非 Map 调 forEach 而崩。删掉即用默认空 Map。
        const appState = { ...((c.appState as Record<string, unknown> | undefined) ?? {}) }
        delete appState.collaborators
        setInitialData({
          elements: (c.elements as unknown[] | undefined) ?? [],
          appState,
          files: (c.files as Record<string, unknown> | undefined) ?? {},
        })
        postToParent({ type: 'ready' })
      })
      .catch((e: Error) => setError(e.message))
  }, [])

  // 2) Auto-save debounce
  const scheduleSave = useCallback(
    (
      elements: unknown[],
      appState: Record<string, unknown>,
      files: Record<string, unknown>,
    ) => {
      if (saveTimerRef.current != null) {
        window.clearTimeout(saveTimerRef.current)
      }
      saveTimerRef.current = window.setTimeout(() => {
        // 不持久化运行时协作态 collaborators（Excalidraw 里是 Map，JSON 化会变 {} 污染下次加载）
        const cleanAppState = { ...appState }
        delete (cleanAppState as Record<string, unknown>).collaborators
        const json = { elements, appState: cleanAppState, files }
        postToParent({ type: 'drawing-changed', json })
        patchDrawing(drwIdRef.current, { content_json: json })
          .then(() => postToParent({ type: 'drawing-saved', ok: true }))
          .catch(() => postToParent({ type: 'drawing-saved', ok: false }))
      }, 1000)
    },
    [],
  )

  // 3) Parent messages
  useEffect(() => {
    const handler = (ev: MessageEvent) => {
      if (ev.origin !== window.location.origin) return
      const msg = ev.data as ParentToChild
      if (msg?.type === 'export-thumbnail') {
        const api = apiRef.current as {
          getSceneElements?: () => unknown[]
          getAppState?: () => Record<string, unknown>
          getFiles?: () => Record<string, unknown>
        } | null
        if (!api) return
        const elements = (api.getSceneElements?.() ?? []) as unknown[]
        const appState = (api.getAppState?.() ?? {}) as Record<string, unknown>
        const files = (api.getFiles?.() ?? {}) as Record<string, unknown>

        // exportToBlob signature varies across versions;ignore type strictness
        ;(exportToBlob as unknown as (opts: Record<string, unknown>) => Promise<Blob>)({
          elements,
          appState: { ...appState, exportBackground: true, exportPadding: 16 },
          files,
          getDimensions: () => ({ width: 800, height: 600 }),
          mimeType: 'image/png',
        })
          .then((blob: Blob) => {
            const reader = new FileReader()
            reader.onloadend = () => {
              const dataUrl = String(reader.result ?? '')
              const base64 = dataUrl.split(',')[1] ?? ''
              postToParent({ type: 'drawing-thumbnail', pngBase64: base64 })
            }
            reader.readAsDataURL(blob)
          })
          .catch(() => {})
      } else if (msg?.type === 'set-readonly') {
        setReadonly(msg.readonly)
      } else if (msg?.type === 'load-revision') {
        const api = apiRef.current as {
          updateScene?: (data: {
            elements: unknown[]
            appState?: Record<string, unknown>
            captureUpdate?: unknown
          }) => void
        } | null
        api?.updateScene?.({
          elements: (msg.json.elements as unknown[] | undefined) ?? [],
          appState: msg.json.appState ?? {},
          // 0.18：加载历史快照属只读查看，不计入 undo 栈
          captureUpdate: CaptureUpdateAction.NEVER,
        })
      }
    }
    window.addEventListener('message', handler)
    return () => window.removeEventListener('message', handler)
  }, [])

  if (error) return <div style={{ padding: 20, color: 'red' }}>错误：{error}</div>
  if (!initialData) return <div style={{ padding: 20 }}>加载中…</div>

  return (
    <div style={{ width: '100vw', height: '100vh' }}>
      <Excalidraw
        langCode="zh-CN"
        excalidrawAPI={(api: unknown) => {
          apiRef.current = api
        }}
        initialData={initialData as never}
        viewModeEnabled={readonly}
        onChange={(elements: unknown, appState: unknown, files: unknown) => {
          if (!readonly) {
            scheduleSave(
              (elements as unknown[]) ?? [],
              (appState as Record<string, unknown>) ?? {},
              (files as Record<string, unknown>) ?? {},
            )
          }
        }}
      />
    </div>
  )
}
