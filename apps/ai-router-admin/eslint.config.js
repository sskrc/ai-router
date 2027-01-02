import js from '@eslint/js'
import globals from 'globals'
import reactHooks from 'eslint-plugin-react-hooks'
import reactRefresh from 'eslint-plugin-react-refresh'
import tseslint from 'typescript-eslint'
import { defineConfig, globalIgnores } from 'eslint/config'

// The rules for the hooks and for what a component file may export, as
// RAG-System's web app has them (its eslint.config.js), at their strictest from
// the start: this app has no backlog. Nothing here imports from that app.
export default defineConfig([
  globalIgnores(['dist', 'e2e/out']),
  {
    files: ['**/*.{ts,tsx}'],
    extends: [js.configs.recommended, tseslint.configs.recommended, reactHooks.configs.flat.recommended, reactRefresh.configs.vite],
    languageOptions: { ecmaVersion: 2020, globals: globals.browser },
    linterOptions: { reportUnusedDisableDirectives: 'error' },
    rules: {
      '@typescript-eslint/no-explicit-any': 'error',
      'react-hooks/exhaustive-deps': 'error',
      'react-hooks/set-state-in-effect': 'error',
      'react-hooks/unsupported-syntax': 'error',
      'react-refresh/only-export-components': 'error',
      // Missing on a page served over plain http from another machine.
      'no-restricted-syntax': ['error', {
        selector: "MemberExpression[property.name='clipboard'][object.name='navigator'], MemberExpression[property.name='clipboard'][object.property.name='navigator']",
        message: 'Copy with components/copy.ts (useCopy, copyText): navigator.clipboard is missing over plain http.',
      }],
    },
  },
  { files: ['src/components/copy.ts'], rules: { 'no-restricted-syntax': 'off' } },
])
