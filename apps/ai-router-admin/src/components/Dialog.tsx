import { useId } from 'react'
import { createPortal } from 'react-dom'
import { useTranslation } from 'react-i18next'
import { X } from 'lucide-react'
import { useModalLayer } from '@rag-system/ui-kit/hooks/useModalLayer'
import styles from './Dialog.module.css'

/**
 * A dialog over the page: a title, a body that scrolls, and a footer for its
 * buttons. The page behind it is out of reach while it is open (the web app's
 * modal layer: Tab and the pointer stay inside, focus comes back), and Escape
 * closes it unless it is `busy`, a call still running for it. Mounted only
 * while it is open.
 */
const Dialog: React.FC<{
  title: React.ReactNode
  onClose: () => void
  busy?: boolean
  /** Wider for a form. */
  wide?: boolean
  role?: 'dialog' | 'alertdialog'
  footer: React.ReactNode
  children: React.ReactNode
}> = ({ title, onClose, busy = false, wide = false, role = 'dialog', footer, children }) => {
  const { t } = useTranslation()
  const titleId = useId()
  const layer = useModalLayer<HTMLDivElement>('all', { onEscape: () => { if (!busy) onClose() } })
  return createPortal(
    <>
      <div className="modal-backdrop" onClick={busy ? undefined : onClose} />
      <div ref={layer} role={role} aria-modal="true" aria-labelledby={titleId} className={`modal-sheet ${styles.sheet} ${wide ? styles.wide : ''}`}>
        <div className={styles.head}>
          <h2 id={titleId} className={styles.title}>{title}</h2>
          <button type="button" className="ui-icon-button" disabled={busy} aria-label={t('common.close')} title={t('common.close')} onClick={onClose}>
            <X size={16} aria-hidden="true" />
          </button>
        </div>
        <div className={styles.body}>{children}</div>
        <div className={styles.foot}>{footer}</div>
      </div>
    </>,
    document.body,
  )
}

export default Dialog
