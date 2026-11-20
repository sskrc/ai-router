import { useTranslation } from 'react-i18next'
import { TriangleAlert } from 'lucide-react'
import type { Problem } from '../api/types'
import { problemKey, statusIn } from './problem'
import styles from './ProblemNote.module.css'

/**
 * What is wrong with a server and what to do next, as two sentences; the router's own text (English) is under
 * "details". `host` is where the server is, `kind` what it is (the kind's label).
 */
const ProblemNote: React.FC<{ problem: Problem; host: string; kind: string; model?: string }> = ({ problem, host, kind, model }) => {
  const { t } = useTranslation()
  const key = problemKey(problem)
  const values = { host: host || '?', kind, model: model ?? '', status: statusIn(problem.detail) }
  return (
    <div className={styles.note}>
      <TriangleAlert size={16} aria-hidden="true" className={styles.icon} />
      <div className={styles.text}>
        <strong>{t(`${key}.what`, values)}</strong>
        <span>{t(`${key}.next`, values)}</span>
        {problem.detail && (
          <details className={styles.details}>
            <summary>{t('admin.problem.details')}</summary>
            <code>{problem.detail}</code>
          </details>
        )}
      </div>
    </div>
  )
}

export default ProblemNote
