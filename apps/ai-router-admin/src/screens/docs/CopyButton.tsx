import { useTranslation } from 'react-i18next'
import { Check, Copy, TriangleAlert } from 'lucide-react'
import { useCopy } from '../../components/copy'
import styles from './CopyButton.module.css'

interface Props {
  /** What goes on the clipboard (a function when the text is long and only needed on the click). */
  text: string | (() => string)
  /** The button's words at rest. */
  label: string
  /** `primary` is the one that stands out (the prompt); `compact` sits in a corner (a code block). */
  variant?: 'primary' | 'secondary' | 'compact'
}

/**
 * A copy button: the label turns into "copied" or "could not copy" for a moment, and the same words are said to a
 * screen reader through a polite live region that is in the page before the words change.
 */
const CopyButton: React.FC<Props> = ({ text, label, variant = 'secondary' }) => {
  const { t } = useTranslation()
  const { state, copy } = useCopy()
  const shown = state === 'copied' ? t('admin.docs.copy.done') : state === 'failed' ? t('admin.docs.copy.failed') : label
  const Icon = state === 'copied' ? Check : state === 'failed' ? TriangleAlert : Copy
  const look = variant === 'primary' ? 'ui-primary-action' : 'ui-secondary-action'
  return (
    <span className={styles.wrap}>
      <button
        type="button"
        className={`${look} ${styles.button} ${variant === 'compact' ? styles.compact : ''} ${state === 'failed' ? styles.failed : ''}`}
        data-copy-state={state}
        aria-label={variant === 'compact' ? label : undefined}
        title={variant === 'compact' ? label : undefined}
        onClick={() => void copy(typeof text === 'function' ? text() : text)}
      >
        <Icon size={14} aria-hidden="true" />
        {(variant !== 'compact' || state !== 'idle') && <span>{shown}</span>}
      </button>
      <span className={styles.live} role="status" aria-live="polite">{state === 'idle' ? '' : shown}</span>
    </span>
  )
}

export default CopyButton
