// 把 @excalidraw/excalidraw 的自托管资源（字体 + 语言包）从 node_modules 复制到 public/。
// 由 predev / prebuild 自动触发，保证 dev 与构建都不依赖外网 CDN（esm.run）。
// 这些资源体积大（~15MB）且可从 node_modules 再生，故 gitignore，不入库。
import { cpSync, mkdirSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const src = join(here, '..', 'node_modules', '@excalidraw', 'excalidraw', 'dist', 'prod')
const dest = join(here, '..', 'public', 'excalidraw-assets')

mkdirSync(dest, { recursive: true })
for (const dir of ['fonts', 'locales']) {
  cpSync(join(src, dir), join(dest, dir), { recursive: true })
}
console.log('[copy-excalidraw-assets] fonts + locales → public/excalidraw-assets/')
