// The single place that answers "does something else already own this key?".
//
// There used to be two answers to that question: a CSS-selector sweep in
// `fileNavigator.ts` and an `instanceof` check inside `mediaShortcuts.ts`.
// They are two rungs of one ladder rather than two competing implementations,
// so both live here and every consumer imports from this file.

const KEYBOARD_INTERACTIVE_SELECTOR = [
    'input',
    'textarea',
    'select',
    'button',
    'a',
    '[role="button"]',
    '[role="link"]',
    '[role="textbox"]',
    '[aria-multiline="true"]',
    '[contenteditable]',
    '.monaco-editor',
    '.cm-editor',
    '.ProseMirror',
    '.no-preview-key-nav',
    '.no-preview-swipe',
].join(',');

export { KEYBOARD_INTERACTIVE_SELECTOR };

/**
 * The wide rung: anything focusable that plausibly wants the raw key -- text
 * entry, embedded editors, activatable controls, and the media players that
 * opt in through `.no-preview-key-nav`. App-level shortcuts stand aside for
 * these unless they declare `allowInEditable`.
 */
export const isKeyboardEditableTarget = (target: EventTarget | null) => {
    if (!(target instanceof Element)) return false;
    if (target instanceof HTMLElement && target.isContentEditable) return true;
    return Boolean(target.closest(KEYBOARD_INTERACTIVE_SELECTOR));
};

/**
 * The narrow rung: only somewhere text is actually being typed. A widget that
 * already owns its subtree (a media player, say) uses this to tell "focus is
 * on my own slider or button" -- where its keys should still fire -- from
 * "focus is in a text field", where they must not.
 */
export const isTextEntryTarget = (target: EventTarget | null) => {
    if (target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) return true;
    if (target instanceof HTMLElement && target.isContentEditable) return true;
    if (target instanceof HTMLInputElement) {
        return target.type !== 'range' && target.type !== 'checkbox' && target.type !== 'radio';
    }
    return false;
};

// Embedded editors swallow plain letters the same way a text field does, but
// they are not text entry in the DOM sense.
const TEXT_EDITOR_SELECTOR = '.monaco-editor, .cm-editor, .ProseMirror';

/**
 * The middle rung: text entry plus the embedded editors. This is what a
 * single-letter shortcut has to stand aside for -- and only that, so pressing
 * `r` still rotates after the user has clicked a toolbar button (which leaves
 * that button focused and would trip `isKeyboardEditableTarget`).
 */
export const isTypingTarget = (target: EventTarget | null) => {
    if (isTextEntryTarget(target)) return true;
    return target instanceof Element && Boolean(target.closest(TEXT_EDITOR_SELECTOR));
};
