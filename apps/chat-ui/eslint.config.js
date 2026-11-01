import js from '@eslint/js'
import globals from 'globals'
import reactHooks from 'eslint-plugin-react-hooks'
import reactRefresh from 'eslint-plugin-react-refresh'
import tseslint from 'typescript-eslint'
import { defineConfig, globalIgnores } from 'eslint/config'
import { clipboardRule, historySelector, keyboardListenerRule } from '@rag-system/ui-kit/eslint-rules'

// The rules for the hooks and for what a component file may export, as
// RAG-System's web app has them (its eslint.config.js), and for the pieces the
// kit owns, at their strictest from the start: the chat moved out of the app
// with no `any` left. Nothing here imports from that app.
const historyRule = {
  selector: historySelector,
  message: 'Do not touch window.history or popstate: the page\'s place is the app\'s router, and the chat has none.',
}

// What the chat asks of a server is a method of its `ChatTransport`, and the
// transport is the app's: the chat makes no request of its own, and does not
// know a route.
const apiPathRules = [
  {
    selector: 'Literal[value=/^\\/api\\//]',
    message: 'The chat names no route: what it asks of a server is a method of ChatTransport, which the app implements.',
  },
  {
    selector: 'TemplateElement[value.raw=/^\\/api\\//]',
    message: 'The chat names no route: what it asks of a server is a method of ChatTransport, which the app implements.',
  },
]

const noRequests = {
  'no-restricted-imports': ['error', { paths: [{ name: 'axios', message: 'The chat makes no request: ask the ChatTransport the app gave it.' }] }],
  'no-restricted-globals': ['error', { name: 'fetch', message: 'The chat makes no request: ask the ChatTransport the app gave it.' }],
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
      'no-restricted-syntax': ['error', ...apiPathRules, keyboardListenerRule, historyRule],
      'no-restricted-properties': clipboardRule,
      ...noRequests,
    },
  },
  {
    // The tests and the fakes the app's own tests borrow write the transport's
    // routes on purpose (a fake's `attachmentUrl`).
    files: ['src/**/__tests__/**', 'src/testing/**'],
    rules: { 'no-restricted-syntax': ['error', keyboardListenerRule, historyRule] },
  },
])
