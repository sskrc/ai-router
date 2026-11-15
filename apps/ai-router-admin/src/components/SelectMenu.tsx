import { useEffect, useId, useRef, useState } from 'react'
import type { KeyboardEvent as ReactKeyboardEvent } from 'react'
import { Check, ChevronDown, Square, SquareCheck } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { isImeComposing } from './ime'

/**
 * The screen's dropdown: one value out of a few, or (`multiple`) several.
 *
 * A bare `<select>` opens the platform's list over the glass; this is a trigger and a plate of rows in the
 * screen's look, and it keeps what a `<select>` had for free: the arrows, Home and End, Escape, Tab, a click
 * outside. Each option can carry an icon and a second line (`meta`: the services are proper nouns that say
 * nothing about what they do), the current value is checked, and the list flips upward when the field sits near
 * the bottom of the window. Rows reuse `.file-context-menu-item`; the look is the `.ui-select-*` block in
 * styles/base.css.
 *
 * `multiple` chooses several (the members of a bundle): a pick turns a row on or off and the list stays open,
 * each row shows a box, and the closed field names the chosen ones.
 *
 * Escape closes the list and goes no further (a dialog that holds the list closes the list, not itself): the
 * key is the list's own, so it is stopped here before the dialog's handler hears it.
 */

/** One choice; `T` narrows the values to a setting's own (a thinking mode, a level). */
export type SelectMenuOption<T extends string = string> = {
  value: T
  label: string
  /** Second line in the list: what picking this one means. */
  meta?: string
  icon?: LucideIcon
}

/** One value, or (`multiple`) several; `toggled` is the row just picked. */
type SelectMenuValue<T extends string> =
  | { multiple?: false; value: T; onChange: (value: T) => void }
  | { multiple: true; value: readonly T[]; onChange: (value: T[], toggled: T) => void }

type SelectMenuProps<T extends string> = SelectMenuValue<T> & {
  options: SelectMenuOption<T>[]
  /** Icon for the closed control when the picked option carries none. */
  icon?: LucideIcon
  disabled?: boolean
  /** Set when a `<label htmlFor>` points at this control. */
  id?: string
  ariaLabel?: string
  /** Shown when `value` is nothing this build offers. */
  placeholder?: string
}

/** Matches `max-height` on `.ui-select-menu`; the flip only needs the bound. */
const MENU_MAX_HEIGHT = 400
/** One row of the list, for deciding which way there is room to open. */
const ROW_HEIGHT = 44

const SelectMenu = <T extends string = string>(props: SelectMenuProps<T>) => {
  const { options, icon: FieldIcon, disabled = false, id, ariaLabel, placeholder } = props
  const chosen: readonly T[] = props.multiple ? props.value : [props.value]
  const [open, setOpen] = useState(false)
  const [above, setAbove] = useState(false)
  const rootRef = useRef<HTMLDivElement>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  const menuId = useId()

  // A click or tap outside closes. Registered only while open, so a form with twenty of these holds no listeners until one is in use.
  useEffect(() => {
    if (!open) return undefined
    const closeIfOutside = (event: MouseEvent | TouchEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) setOpen(false)
    }
    document.addEventListener('mousedown', closeIfOutside)
    document.addEventListener('touchstart', closeIfOutside)
    return () => {
      document.removeEventListener('mousedown', closeIfOutside)
      document.removeEventListener('touchstart', closeIfOutside)
    }
  }, [open])

  const selected = options.filter((option) => chosen.includes(option.value))
  const optionElements = () => Array.from(rootRef.current?.querySelectorAll<HTMLButtonElement>('[role="option"]') ?? [])

  const openMenu = () => {
    const rect = triggerRef.current?.getBoundingClientRect()
    if (rect) {
      // A field low in a long form would otherwise open into the fold; open upward when that side has more room.
      const wanted = Math.min(MENU_MAX_HEIGHT, options.length * ROW_HEIGHT)
      const below = window.innerHeight - rect.bottom
      setAbove(below < wanted && rect.top > below)
    }
    setOpen(true)
    // Focus the current value, so the keyboard lands where the eye does.
    window.requestAnimationFrame(() => {
      const items = optionElements()
      ;(items.find((item) => item.getAttribute('aria-selected') === 'true') ?? items[0])?.focus()
    })
  }

  const closeMenu = (refocus = true) => {
    setOpen(false)
    if (refocus) triggerRef.current?.focus()
  }

  const pick = (option: SelectMenuOption<T>) => {
    if (props.multiple) {
      const on = !chosen.includes(option.value)
      props.onChange(options.map((other) => other.value).filter((other) => (other === option.value ? on : chosen.includes(other))), option.value)
      return
    }
    props.onChange(option.value)
    closeMenu()
  }

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (disabled) return
    if (!open) {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault()
        openMenu()
      }
      return
    }
    if (event.key === 'Escape') {
      event.stopPropagation()
      // While an input method is composing, Escape is the composition's (it cancels it): the list stays.
      if (isImeComposing(event)) return
      event.preventDefault()
      if (!event.repeat) closeMenu()
      return
    }
    if (event.key === 'Tab') {
      setOpen(false)
      return
    }
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return
    const items = optionElements()
    if (items.length === 0) return
    event.preventDefault()
    const current = items.findIndex((item) => item === document.activeElement)
    const next =
      event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1 : event.key === 'ArrowDown' ? (current + 1) % items.length : (current - 1 + items.length) % items.length
    items[next].focus()
  }

  const TriggerIcon = (selected.length === 1 ? selected[0].icon : undefined) ?? FieldIcon
  const shown = selected.length > 0 ? selected.map((option) => option.label).join('、') : (placeholder ?? chosen.join('、'))

  return (
    <div ref={rootRef} className={`ui-select${disabled ? ' is-disabled' : ''}`} onKeyDown={handleKeyDown}>
      <button
        ref={triggerRef}
        type="button"
        id={id}
        className={`ui-select-trigger${open ? ' is-open' : ''}`}
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={menuId}
        aria-label={ariaLabel}
        disabled={disabled}
        onClick={() => (open ? closeMenu(false) : openMenu())}
      >
        <span className="ui-select-value">
          {TriggerIcon && <TriggerIcon size={18} className="ui-select-icon" />}
          <span className="ui-text-ellipsis">{shown}</span>
        </span>
        <ChevronDown size={18} className="ui-select-chevron" />
      </button>

      {open && !disabled && (
        <div id={menuId} role="listbox" aria-multiselectable={props.multiple || undefined} className={`ui-select-menu${above ? ' ui-select-menu--above' : ''}`}>
          {options.map((option) => {
            const OptionIcon = option.icon
            const isSelected = chosen.includes(option.value)
            return (
              <button
                key={option.value}
                type="button"
                role="option"
                aria-selected={isSelected}
                className={`file-context-menu-item ui-select-option${isSelected ? ' is-selected' : ''}`}
                onClick={() => pick(option)}
              >
                {OptionIcon && <OptionIcon size={16} className="ui-select-icon" />}
                <span className="ui-select-option-text">
                  <span className="ui-text-ellipsis">{option.label}</span>
                  {option.meta && <span className="ui-select-option-meta">{option.meta}</span>}
                </span>
                {props.multiple ? (
                  isSelected ? <SquareCheck size={16} className="ui-select-option-mark" /> : <Square size={16} className="ui-select-option-mark" />
                ) : isSelected ? (
                  <Check size={16} className="ui-select-option-mark" />
                ) : null}
              </button>
            )
          })}
        </div>
      )}
    </div>
  )
}

export default SelectMenu
