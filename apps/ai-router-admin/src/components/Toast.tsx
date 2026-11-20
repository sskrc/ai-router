import { useEffect } from 'react'
import { useTranslation } from 'react-i18next'
import { X } from 'lucide-react'
import styles from './Toast.module.css'

/** What a toast says, and the one thing it offers (an "undo"). */
export interface ToastMessage {
  id: number
  text: string
  tone?: 'good' | 'warn'
  action?: { label: string; run: () => void }
}

const STAYS_MS = 12_000

/**
 * A word at the foot of the page after a change that was saved at once: what was done, and "undo" where the change can be
 * taken back. It goes by itself after a while; a new one replaces it.
 */
const Toast: React.FC<{ toast: ToastMessage | undefined; onClose: () => void }> = ({ toast, onClose }) => {
  const { t } = useTranslation()
  const id = toast?.id
  useEffect(() => {
    if (id === undefined) return undefined
    const timer = setTimeout(onClose, STAYS_MS)
    return () => clearTimeout(timer)
  }, [id, onClose])
  if (!toast) return null
  return (
    <div className={`${styles.toast} ${toast.tone === 'warn' ? styles.warn : ''}`} role="status" aria-live="polite">
      <span className={styles.text}>{toast.text}</span>
      {toast.action && (
        <button type="button" className={styles.action} onClick={() => { toast.action?.run(); onClose() }}>{toast.action.label}</button>
      )}
      <button type="button" className="ui-icon-button" aria-label={t('admin.common.close')} title={t('admin.common.close')} onClick={onClose}>
        <X size={14} aria-hidden="true" />
      </button>
    </div>
  )
}

export default Toast
