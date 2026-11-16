import { useTranslation } from 'react-i18next'
import { Gauge } from 'lucide-react'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { BenchmarksAnswer, RowStatus } from '../../api/types'
import { hrefOf } from '../../hashTab'
import { agoText, dateTimeText } from './benchmarkFormat'
import { benchRowsOf, slowRows, tallyOf } from './benchmarkView'
import type { BenchRow } from './benchmarkView'
import GradeBadge from './GradeBadge'
import { GRADES } from './grades'
import styles from './BenchmarkSummary.module.css'

/** The names of the first few rows, then "and n more". */
const NamesLine: React.FC<{ label: string; rows: readonly BenchRow[]; tone: string }> = ({ label, rows, tone }) => {
  const { t } = useTranslation()
  const shown = rows.slice(0, 4)
  return (
    <p className={`${styles.line} ${tone}`}>
      <strong>{label}</strong>
      <span className={styles.names}>
        {shown.map((row) => row.name).join(t('admin.dashboard.benchmark.separator'))}
        {rows.length > shown.length && t('admin.dashboard.benchmark.more', { count: rows.length - shown.length })}
      </span>
    </p>
  )
}

/**
 * The dashboard's card for the benchmark: when the last measurement was, how the measured models stand by step,
 * which are slow and which could not be measured, and the way to the benchmark screen. It reads the same answer
 * as that screen and counts the same way (`benchRowsOf`), so a result that no longer fits its row is not counted.
 */
const BenchmarkSummary: React.FC<{
  rows: readonly AiEndpoint[]
  statuses: readonly RowStatus[]
  answer: BenchmarksAnswer
  /** When the answer came (ms): "3 hours ago" is counted from it. */
  answeredAt: number
}> = ({ rows, statuses, answer, answeredAt }) => {
  const { t, i18n } = useTranslation()
  const items = benchRowsOf(rows, statuses, answer.results, answer.progress, (service) => t(`admin.kinds.services.${service}.label`, service))
  const tally = tallyOf(items)
  const measured = tally.total - tally.unmeasured
  const slow = slowRows(items)
  const failed = items.filter((row) => row.state === 'failed')
  const graded = GRADES.reduce((sum, grade) => sum + tally.grades[grade], 0)
  const progress = answer.progress
  return (
    <div className={`panel ${styles.card}`}>
      {answer.running && (
        <p className={styles.running} role="status">
          <Gauge size={16} aria-hidden="true" /> {progress ? t('admin.dashboard.benchmark.running', { done: Math.min(progress.done, progress.total), total: progress.total }) : t('admin.dashboard.benchmark.runningNoCount')}
        </p>
      )}
      {tally.lastAt === null ? (
        <p className={styles.none}>{t(items.length === 0 ? 'admin.dashboard.benchmark.noRows' : 'admin.dashboard.benchmark.never')}</p>
      ) : (
        <>
          <p className={styles.last}>
            <span className={styles.label}>{t('admin.dashboard.benchmark.last')}</span>
            <strong>{agoText(tally.lastAt, answeredAt, i18n.language)}</strong>
            <span className={styles.sub}>{dateTimeText(tally.lastAt, i18n.language)}</span>
            <span className={styles.sub}>{t('admin.dashboard.benchmark.measuredOf', { measured, total: tally.total })}</span>
          </p>
          <ul className={styles.tally} aria-label={t('admin.benchmark.tally.label')}>
            {GRADES.map((grade) => (
              <li key={grade}><GradeBadge kind={grade} count={tally.grades[grade]} /></li>
            ))}
            {tally.ungraded > 0 && <li><GradeBadge kind="none" count={tally.ungraded} /></li>}
            <li><GradeBadge kind="failed" count={tally.failed} /></li>
            <li><GradeBadge kind="unmeasured" count={tally.unmeasured} /></li>
          </ul>
          {slow.length > 0 && <NamesLine label={t('admin.dashboard.benchmark.slow')} rows={slow} tone={styles.toneBad} />}
          {slow.length === 0 && graded > 0 && <p className={`${styles.line} ${styles.toneGood}`}><strong>{t('admin.dashboard.benchmark.noSlow')}</strong></p>}
          {failed.length > 0 && <NamesLine label={t('admin.dashboard.benchmark.failed')} rows={failed} tone={styles.toneBad} />}
        </>
      )}
      <a className={`ui-secondary-action ${styles.link}`} href={hrefOf('benchmark')}>{t(tally.lastAt === null && items.length > 0 ? 'admin.dashboard.benchmark.startLink' : 'admin.dashboard.benchmark.open')}</a>
    </div>
  )
}

export default BenchmarkSummary
