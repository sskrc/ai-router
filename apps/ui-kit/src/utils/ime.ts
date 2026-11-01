/**
 * Whether a key event is part of an IME composition rather than a key the
 * user meant for the page.
 *
 * While a Japanese (or Chinese, Korean) IME is composing, Enter confirms the
 * conversion and Escape cancels it. Browsers still deliver those as `keydown`:
 * macOS Chrome, Safari and Firefox send `key: 'Escape'` / `'Enter'` with
 * `isComposing: true`, and Safari sends the Enter that ends a composition with
 * `keyCode: 229` and `isComposing: false`. Code that acts on Enter or Escape
 * without asking this submits a half-typed name or closes the preview the user
 * was typing in (PA-293, PA-282).
 *
 * Takes a DOM `KeyboardEvent` or a React synthetic one (read through
 * `nativeEvent`, since React's own `isComposing` is not on every version's
 * type).
 */
interface KeyEventFields {
    isComposing?: boolean;
    keyCode?: number;
}

export const isImeComposing = (event: KeyEventFields & { nativeEvent?: KeyEventFields }): boolean => {
    const native = event.nativeEvent ?? event;
    return native.isComposing === true || native.keyCode === 229;
};
