import js from '@eslint/js'
import globals from 'globals'
import reactHooks from 'eslint-plugin-react-hooks'
import reactRefresh from 'eslint-plugin-react-refresh'
import tseslint from 'typescript-eslint'
import { defineConfig, globalIgnores } from 'eslint/config'
import { clipboardRule, historySelector, keyboardListenerRule } from './eslint-rules.js'

// The rules for the hooks and for what a component file may export, as
// RAG-System's web app has them (its eslint.config.js), and for the pieces the
// kit owns, at their strictest from the start: the kit moved out of the app
// with no `any` left. Nothing here imports from that app.
const historyRule = {
  selector: historySelector,
  message: 'Do not touch window.history or popstate: the page\'s place is the app\'s router, and the kit has no router.',
}

// A kit makes no request of its own: what a component needs from a server
// comes in through a prop or a context (the Markdown's PlantUML server, the
// speech source), so that an app can put the kit in front of any server.
const noRequests = {
  'no-restricted-imports': ['error', { paths: [{ name: 'axios', message: 'The kit makes no request: take what it needs from a prop or a context.' }] }],
  'no-restricted-globals': ['error', { name: 'fetch', message: 'The kit makes no request: take what it needs from a prop or a context.' }],
}

export default defineConfig([
  globalIgnores(['dist']),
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
      // An ambient declaration for a library that ships none (markdown/plantuml-encoder.d.ts)
      // is named by the file that imports the library, so that every app that
      // type-checks the kit's source sees it without a line of its own.
      '@typescript-eslint/triple-slash-reference': ['error', { path: 'always', types: 'never', lib: 'never' }],
      'no-restricted-syntax': ['error', keyboardListenerRule, historyRule],
      'no-restricted-properties': clipboardRule,
      ...noRequests,
    },
  },
  {
    // The dispatcher itself: the one keydown listener.
    files: ['src/shortcuts/**/*.{ts,tsx}'],
    ignores: ['src/**/__tests__/**'],
    rules: { 'no-restricted-syntax': ['error', historyRule] },
  },
  {
    // The one module that touches navigator.clipboard.
    files: ['src/utils/clipboard.ts'],
    rules: { 'no-restricted-properties': 'off' },
  },
])
