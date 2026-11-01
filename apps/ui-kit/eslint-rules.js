// The rules about what the kit owns, shared by this package's own ESLint
// configuration and by every app that uses the kit (RAG-System's web app imports them
// as `@rag-system/ui-kit/eslint-rules`), so that one sentence of each is
// written once.

/**
 * The keyboard has one listener, the shortcut dispatcher's: a component
 * declares a scope and registers handlers in the registry. Window and
 * document listeners each decided for themselves whether a dialog was open,
 * and an Escape closed the dialog and the preview under it
 * (architecture-review-shortcuts-2026-10-18.md). A focused widget's own
 * React onKeyDown is fine.
 */
export const keyboardListenerRule = {
  selector:
    "CallExpression[callee.property.name='addEventListener'] > Literal.arguments:first-child[value=/^key(down|up|press)$/], AssignmentExpression > MemberExpression.left[property.name=/^onkey(down|up|press)$/]",
  message:
    'Do not listen for keys on the window or the document. Add a row to the shortcut registry (ui-kit shortcuts/registry.ts) and handle it with useShortcutScope + useShortcuts (a dialog: useModalLayer({ onEscape }); a menu: <ShortcutModalScope onClose>).',
}

/** The selector of what touches the browser's history: it belongs to the app's router. */
export const historySelector =
  "MemberExpression[object.name='window'][property.name='history'], MemberExpression[object.name='history'][property.name=/^(pushState|replaceState|back|forward|go|state)$/], CallExpression[callee.property.name='addEventListener'] > Literal.arguments:first-child[value='popstate'], NewExpression[callee.name='PopStateEvent']"

/**
 * navigator.clipboard does not exist over plain HTTP (the dev instance and
 * LAN installs are not a secure context). Direct calls copied nothing and
 * still showed the check mark (PA-260). utils/clipboard.ts falls back and
 * reports whether anything was copied.
 */
export const clipboardRule = [
  'error',
  {
    property: 'clipboard',
    message:
      'Use copyTextToClipboard (or copyBlobToClipboard) from ui-kit utils/clipboard.ts: navigator.clipboard is undefined outside a secure context. Show a failure when it returns false.',
  },
]
