// ESLint 9 flat config：Vue 3 + TS。essential 级别管正确性，避免对存量代码大规模风格翻新。
import pluginVue from 'eslint-plugin-vue'
import tseslint from 'typescript-eslint'
import globals from 'globals'

export default tseslint.config(
  { ignores: ['dist/**', 'node_modules/**', 'public/**', '*.d.ts'] },
  ...tseslint.configs.recommended,
  ...pluginVue.configs['flat/essential'],
  {
    files: ['**/*.vue'],
    languageOptions: {
      parserOptions: {
        parser: tseslint.parser,
        extraFileExtensions: ['.vue'],
        sourceType: 'module',
      },
    },
  },
  {
    languageOptions: {
      globals: { ...globals.browser },
    },
  },
  {
    files: ['*.config.{js,mjs,ts}', 'vite.config.ts'],
    languageOptions: {
      globals: { ...globals.node },
    },
  },
  {
    rules: {
      // 视图组件单词名（Login.vue / Board.vue 等）是项目既有约定
      'vue/multi-word-component-names': 'off',
      // 存量代码有少量 any，先警示不阻断；新代码避免
      '@typescript-eslint/no-explicit-any': 'warn',
      // 下划线前缀 = 有意忽略的参数/变量（如占位参数 _w）
      '@typescript-eslint/no-unused-vars': [
        'error',
        { argsIgnorePattern: '^_', varsIgnorePattern: '^_', caughtErrorsIgnorePattern: '^_' },
      ],
      // catch {} 空块用于"静默跳过"是项目惯用法
      'no-empty': ['error', { allowEmptyCatch: true }],
    },
  },
)
