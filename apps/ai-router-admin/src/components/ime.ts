/**
 * Whether a key event is part of an input method's composition (Japanese, Chinese, Korean) and not a key meant
 * for the page: Enter then confirms the conversion and Escape cancels it. Safari sends the Enter that ends a
 * composition with `keyCode` 229 and `isComposing: false`.
 */
interface KeyEventFields {
  isComposing?: boolean
  keyCode?: number
}

export const isImeComposing = (event: KeyEventFields & { nativeEvent?: KeyEventFields }): boolean => {
  const native = event.nativeEvent ?? event
  return native.isComposing === true || native.keyCode === 229
}
