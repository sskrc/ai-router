import { useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Check, Copy, TriangleAlert } from 'lucide-react'
import Dialog from '../../components/Dialog'
import styles from './SecretDialog.module.css'

/**
 * The new token, once. The router keeps only its hash, so this is the one
 * time anyone can read it; the dialog says so, and offers to copy it. The
 * secret lives in this component's props and nowhere else on the page.
 */
const SecretDialog: React.FC<{ name: string; secret: string; onClose: () => void }> = ({ name, secret, onClose }) => {
  const { t } = useTranslation()
  const field = useRef<HTMLInputElement>(null)
  const [copied, setCopied] = useState(false)

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(secret)
      setCopied(true)
    } catch {
      // Not a secure context, or refused: select it, so Ctrl+C takes it.
      field.current?.select()
    }
  }

  return (
    <Dialog
      role="alertdialog"
      title={t('admin.tokens.secretTitle', { name })}
      onClose={onClose}
      footer={<button type="button" className="ui-primary-action" onClick={onClose}>{t('admin.tokens.secretDone')}</button>}
    >
      <p className={styles.warning} role="note">
        <TriangleAlert size={16} aria-hidden="true" />
        <span>{t('admin.tokens.secretOnce')}</span>
      </p>
      <div className={styles.row}>
        <input ref={field} className={`glass-input ${styles.secret}`} readOnly value={secret} aria-label={t('admin.tokens.secretField')} spellCheck={false} onFocus={(event) => event.currentTarget.select()} />
        <button type="button" className="ui-secondary-action" onClick={() => void copy()}>
          {copied ? <Check size={16} aria-hidden="true" /> : <Copy size={16} aria-hidden="true" />}
          {copied ? t('admin.tokens.copied') : t('admin.tokens.copy')}
        </button>
      </div>
      <p className="ui-field-hint">{t('admin.tokens.secretUse')}</p>
    </Dialog>
  )
}

export default SecretDialog
