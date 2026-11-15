import { useTranslation } from 'react-i18next'
import { TriangleAlert } from 'lucide-react'
import type { AdminApiError } from '../api/client'
import { errorKey, reasonsOf } from './errorText'
import styles from './ErrorNote.module.css'

/** What a failed call says: the screen's sentence for its code, and the router's reasons under it where it gave them. */
const ErrorNote: React.FC<{ error: AdminApiError }> = ({ error }) => {
  const { t } = useTranslation()
  return (
    <div className={styles.note} role="alert">
      <TriangleAlert size={16} aria-hidden="true" className={styles.icon} />
      <div className={styles.text}>
        <span>{t(errorKey(error))}</span>
        {reasonsOf(error).map((reason) => <span key={`${reason.key}-${reason.field}`}>{t(reason.key, { field: reason.field })}</span>)}
        {error.detail && <code className={styles.detail}>{error.detail}</code>}
      </div>
    </div>
  )
}

export default ErrorNote
