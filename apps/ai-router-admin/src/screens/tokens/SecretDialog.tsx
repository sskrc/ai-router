import { useRef } from 'react'
import { useTranslation } from 'react-i18next'
import { Check, Copy, TriangleAlert } from 'lucide-react'
import { useCopy } from '../../components/copy'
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
  const { state, copy } = useCopy()

  const onCopy = async () => {
    // When neither way worked, the token is left selected, so Ctrl+C takes it.
    if (await copy(secret)) return
    field.current?.focus()
    field.current?.select()
  }
  const Icon = state === 'copied' ? Check : state === 'failed' ? TriangleAlert : Copy
  const said = state === 'copied' ? t('admin.tokens.copied') : state === 'failed' ? t('admin.docs.copy.failed') : ''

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
        <input ref={field} className={`ui-input ${styles.secret}`} readOnly value={secret} aria-label={t('admin.tokens.secretField')} spellCheck={false} onFocus={(event) => event.currentTarget.select()} />
        <button type="button" className="ui-secondary-action" data-copy-state={state} onClick={() => void onCopy()}>
          <Icon size={16} aria-hidden="true" />
          {said || t('admin.tokens.copy')}
        </button>
      </div>
      <p className="ui-field-hint">{t('admin.tokens.secretUse')}</p>
    </Dialog>
  )
}

export default SecretDialog
