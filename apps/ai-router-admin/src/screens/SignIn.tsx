import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { ShieldCheck } from 'lucide-react'
import { AdminApiError, adminApi } from '../api/client'
import { errorKey } from '../components/errorText'
import styles from './SignIn.module.css'

/**
 * Asks for an admin token and tries it on the router before keeping it: a
 * token that is refused (not one, revoked, or not an admin's) is said here and
 * not kept.
 */
const SignIn: React.FC<{ onSignedIn: (token: string) => void }> = ({ onSignedIn }) => {
  const { t } = useTranslation()
  const [token, setToken] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<AdminApiError>()

  const submit = async (event: React.FormEvent) => {
    event.preventDefault()
    const candidate = token.trim()
    if (!candidate || busy) return
    setBusy(true)
    setError(undefined)
    try {
      await adminApi(candidate).tokens()
      onSignedIn(candidate)
    } catch (caught) {
      setError(caught instanceof AdminApiError ? caught : new AdminApiError(0, 'unreachable'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className={styles.page}>
      <form className={`glass ${styles.card}`} onSubmit={submit}>
        <h1 className={styles.title}>
          <ShieldCheck size={22} aria-hidden="true" /> AI-Router
        </h1>
        <p className={styles.lead}>{t('admin.signIn.lead')}</p>
        <label className="ui-field-label" htmlFor="admin-token">
          {t('admin.signIn.token')}
        </label>
        <input
          id="admin-token"
          type="password"
          autoComplete="off"
          spellCheck={false}
          className="glass-input"
          value={token}
          placeholder="air_…"
          onChange={(event) => setToken(event.target.value)}
        />
        <p className="ui-field-hint">{t('admin.signIn.hint')}</p>
        {error && (
          <p className={styles.error} role="alert">
            {t(errorKey(error))}
          </p>
        )}
        <button type="submit" className="ui-primary-action" disabled={busy || !token.trim()} aria-busy={busy}>
          {t('admin.signIn.submit')}
        </button>
      </form>
    </div>
  )
}

export default SignIn
