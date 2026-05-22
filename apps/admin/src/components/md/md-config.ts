import { config } from 'md-editor-v3'

let configured = false

/**
 * 禁用所有需要外部 unpkg.com CDN 的扩展（katex / mermaid / echarts / cropperjs /
 * prettier / screenfull / highlight / iconfont），避免：
 *  1. 浏览器"跟踪保护"拦截带来的 console 警告污染
 *  2. 不必要的外网请求（私有部署 + 离线场景下尤其要紧）
 *
 * 失去的：代码块高亮、数学公式、流程图、ECharts 图、图片裁剪、Prettier 格式化、全屏。
 * 保留的：纯 Markdown 语法 + 工具栏（标题/粗体/列表/链接/表格等基础功能）。
 *
 * 如果以后需要代码高亮，安装 `highlight.js` 然后传 instance 进来即可。
 */
export function ensureMdConfig() {
  if (configured) return
  configured = true

  // 用 as never 兜底类型差异 — md-editor-v3 的 d.ts 字段较严
  config({
    editorExtensions: {
      prettier: {
        prettierInstance: null,
        parserMarkdownInstance: null,
        standaloneJs: '',
        parserMarkdownJs: '',
      },
      highlight: { js: '', css: { atom: { light: '', dark: '' } } as never },
      katex: { instance: null, js: '', css: '' },
      mermaid: { instance: null, js: '' },
      echarts: { instance: null, js: '' },
      cropper: { instance: null, js: '', css: '' },
      screenfull: { instance: null, js: '' },
    },
  })
}
