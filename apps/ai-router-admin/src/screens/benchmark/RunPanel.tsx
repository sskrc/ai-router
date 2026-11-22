import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import { Gauge, Info, Play, Square, TriangleAlert } from 'lucide-react'
import type { AdminApiError } from '../../api/client'
import ErrorNote from '../../components/ErrorNote'
import type { BenchProgress } from '../../api/types'
import { KindMark } from '../../kinds/KindMark'
import type { BenchRow } from './benchmarkView'
import styles from './RunPanel.module.css'

interface Props {
  running: boolean
  progress: BenchProgress | undefined
  /** The row being measured, when the router names it and the table has it. */
  measuring: BenchRow | undefined
  /** How many rows a plain "measure" covers now (the default rows, or all of them when the costly are included). */
  targetCount: number
  includeCostly: boolean
  onIncludeCostly: (on: boolean) => void
  selectedCount: number
  starting: boolean
  startError: AdminApiError | null
  /** A start was refused because a run was already running. */
  alreadyRunning: boolean
  cancelling: boolean
  cancelError: AdminApiError | null
  onStart: () => void
  onStartSelected: () => void
  onClearSelection: () => void
  onCancel: () => void
  /** At the end of the row: the table's refresh. */
  trailing?: React.ReactNode
}

/**
 * The one row of controls above the table (admin-tables-tokens-benchmark-2026-11-22.md B3): measure, measure the
 * ticked lines, include what is billed or heavy; and while a run runs, how far it is, which line it is on and the
 * button to stop it. A run is one at a time (a second would measure the first), so while one runs the start
 * buttons are away and the progress is what the row shows.
 */
const RunPanel: React.FC<Props> = (props) => {
  const { t } = useTranslation()
  const costlyId = useId()
  const { running, progress, measuring } = props
  const total = progress?.total ?? 0
  const done = Math.min(progress?.done ?? 0, total)

  if (running) {
    return (
      <section className={`panel ${styles.panel}`} aria-label={t('admin.benchmark.run.runningTitle')} aria-live="polite">
        {props.alreadyRunning && <p className={styles.info} role="status"><Info size={16} aria-hidden="true" /> {t('admin.benchmark.run.alreadyRunning')}</p>}
        {progress ? (
          <>
            <div className={styles.progressLine}>
              <Gauge size={18} aria-hidden="true" className={styles.gauge} />
              <strong className={styles.count}>{t('admin.benchmark.run.progress', { done, total })}</strong>
              <div className={styles.bar} role="progressbar" aria-label={t('admin.benchmark.run.progressLabel')} aria-valuemin={0} aria-valuemax={total} aria-valuenow={done}>
                <div className={styles.fill} style={{ width: total === 0 ? '0%' : `${Math.round((done / total) * 100)}%` }} />
              </div>
            </div>
            <p className={styles.current}>
              {measuring ? (
                <>
                  {t('admin.benchmark.run.current')} <KindMark service={measuring.service} size={16} /> <strong>{measuring.name}</strong>
                </>
              ) : (
                t('admin.benchmark.run.currentNone')
              )}
            </p>
          </>
        ) : (
          <p className={styles.current}>{t('admin.benchmark.run.noProgress')}</p>
        )}
        <div className={styles.actions}>
          <button type="button" className="ui-outline-action" disabled={props.cancelling} aria-busy={props.cancelling} onClick={props.onCancel}>
            <Square size={14} aria-hidden="true" /> {t(props.cancelling ? 'admin.benchmark.run.cancelling' : 'admin.benchmark.run.cancel')}
          </button>
          <span className={styles.hint}>{t(props.cancelling ? 'admin.benchmark.run.cancellingHint' : 'admin.benchmark.run.cancelHint')}</span>
          {props.trailing && <span className={styles.trailing}>{props.trailing}</span>}
        </div>
        {props.cancelError && <ErrorNote error={props.cancelError} />}
      </section>
    )
  }

  return (
    <section className={`panel ${styles.panel}`} aria-label={t('admin.benchmark.run.title')}>
      <div className={styles.actions}>
        <button type="button" className="ui-primary-action" disabled={props.starting || props.targetCount === 0} aria-busy={props.starting}
          title={t(props.includeCostly ? 'admin.benchmark.run.leadAll' : 'admin.benchmark.run.leadDefault')} onClick={props.onStart}>
          <Play size={14} aria-hidden="true" /> {t(props.includeCostly ? 'admin.benchmark.run.startAll' : 'admin.benchmark.run.start', { count: props.targetCount })}
        </button>
        {props.selectedCount > 0 && (
          <>
            <button type="button" className="ui-secondary-action" disabled={props.starting} onClick={props.onStartSelected}>
              <Play size={14} aria-hidden="true" /> {t('admin.benchmark.run.startSelected', { count: props.selectedCount })}
            </button>
            <button type="button" className="ui-outline-action" disabled={props.starting} onClick={props.onClearSelection}>{t('admin.benchmark.run.clearSelection')}</button>
          </>
        )}
        <span className={styles.costly}>
          <input id={costlyId} type="checkbox" checked={props.includeCostly} onChange={(event) => props.onIncludeCostly(event.target.checked)} />
          <label htmlFor={costlyId}>{t('admin.benchmark.run.includeCostly')}</label>
        </span>
        {props.trailing && <span className={styles.trailing}>{props.trailing}</span>}
      </div>
      {props.includeCostly && (
        <p className={styles.warning} role="note"><TriangleAlert size={16} aria-hidden="true" /> {t('admin.benchmark.run.costlyWarning')}</p>
      )}
      {props.startError && <ErrorNote error={props.startError} />}
    </section>
  )
}

export default RunPanel
