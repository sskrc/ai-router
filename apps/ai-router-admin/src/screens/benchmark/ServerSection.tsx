import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import { Play } from 'lucide-react'
import { KindMark, PlaceTag } from '../../kinds/KindMark'
import { agoText, dateTimeText, durationText, metricText } from './benchmarkFormat'
import { errorWordsKey, tallyOf, urlText } from './benchmarkView'
import type { BenchRow, BenchServer } from './benchmarkView'
import GradeBadge from './GradeBadge'
import type { BadgeKind } from './GradeBadge'
import { UNIT_AFTER, limitNumber, limitOf, scaleOf } from './grades'
import styles from './ServerSection.module.css'

const badgeOf = (row: BenchRow): BadgeKind => {
  if (row.measuring) return 'measuring'
  if (row.state === 'ok') return row.result?.grade ?? 'none'
  return row.state
}

/** What a row's badge title says: the limit the step asks of the number, for a graded kind. */
const useBadgeTitle = () => {
  const { t } = useTranslation()
  return (row: BenchRow): string | undefined => {
    const grade = row.result?.grade
    const scale = row.result ? scaleOf(row.result.kind) : undefined
    if (!grade || !scale) return undefined
    const { limit, relation } = limitOf(scale, grade)
    return t('admin.benchmark.badgeTitle', { rule: t(`admin.benchmark.guide.${relation}`, { value: `${limitNumber(limit)}${UNIT_AFTER[scale.metric] ?? ''}` }) })
  }
}

interface RowProps {
  row: BenchRow
  selected: boolean
  onSelect: (on: boolean) => void
  onMeasure: () => void
  running: boolean
  nowMs: number
}

const ResultCell: React.FC<{ row: BenchRow }> = ({ row }) => {
  const { t } = useTranslation()
  const result = row.result
  if (!result) {
    return <span className={styles.quiet}>{t(row.stale ? 'admin.benchmark.row.stale' : 'admin.benchmark.row.neverMeasured')}</span>
  }
  if (result.status === 'failed') {
    const words = errorWordsKey(result.error?.code ?? '')
    return (
      <div className={styles.failure}>
        <strong>{t(`admin.benchmark.errors.${words}.what`)}</strong>
        <span>{t(`admin.benchmark.errors.${words}.next`)}</span>
        {result.error?.message && <code className={styles.detail} title={result.error.message}>{result.error.message}</code>}
      </div>
    )
  }
  const [main, ...others] = result.metrics
  const mainText = main ? metricText(main, t) : null
  return (
    <div className={styles.result}>
      {mainText && (
        <div className={styles.main}>
          <span className={styles.value}>{mainText.value}</span>
          <span className={styles.metricName}>{mainText.nameKey ? t(mainText.nameKey) : mainText.key}</span>
        </div>
      )}
      {others.length > 0 && (
        <ul className={styles.others}>
          {others.map((metric) => {
            const text = metricText(metric, t)
            return <li key={metric.key}><span className={styles.metricName}>{text.nameKey ? t(text.nameKey) : text.key}</span> <span className={styles.otherValue}>{text.value}</span></li>
          })}
        </ul>
      )}
      {result.summary && <p className={styles.summary}>{result.summary}</p>}
    </div>
  )
}

const BenchRowLine: React.FC<RowProps> = ({ row, selected, onSelect, onMeasure, running, nowMs }) => {
  const { t, i18n } = useTranslation()
  const badgeTitle = useBadgeTitle()
  const result = row.result
  const kindLabel = t(`admin.kinds.services.${row.service}.label`, row.service)
  const sub = row.model && row.model !== row.name ? row.model : row.name !== kindLabel ? kindLabel : null
  return (
    <tr className={`${styles.row} ${row.state === 'failed' ? styles.rowFailed : ''}`} data-state={row.measuring ? 'measuring' : row.state}>
      <td className={styles.pick}>
        {row.id !== null && (
          <input type="checkbox" checked={selected} aria-label={t('admin.benchmark.row.select', { name: row.name })} onChange={(event) => onSelect(event.target.checked)} />
        )}
      </td>
      <th scope="row" className={styles.model}>
        <span className={`ui-text-ellipsis ${styles.name}`} title={row.name}>{row.name}</span>
        {sub && <span className={`ui-text-ellipsis ${styles.sub}`} title={sub}>{sub}</span>}
      </th>
      <td className={styles.grade} data-label={t('admin.benchmark.columns.grade')}>
        <GradeBadge kind={badgeOf(row)} title={badgeTitle(row)} />
      </td>
      <td className={styles.resultCell} data-label={t('admin.benchmark.columns.result')}>
        <ResultCell row={row} />
      </td>
      <td className={styles.took} data-label={t('admin.benchmark.columns.took')}>
        {result ? durationText(result.took_ms) : <span className={styles.quiet}>—</span>}
      </td>
      <td className={styles.when} data-label={t('admin.benchmark.columns.when')}>
        {result ? (
          <>
            <span>{agoText(result.measured_at, nowMs, i18n.language)}</span>
            <span className={styles.sub}>{dateTimeText(result.measured_at, i18n.language)}</span>
          </>
        ) : (
          <span className={styles.quiet}>—</span>
        )}
      </td>
      <td className={styles.action}>
        {row.id !== null && (
          <button type="button" className="ui-outline-action" disabled={running} title={running ? t('admin.benchmark.row.measureBusy') : undefined} aria-label={t('admin.benchmark.row.measureOne', { name: row.name })} onClick={onMeasure}>
            <Play size={14} aria-hidden="true" /> {t('admin.benchmark.row.measure')}
          </button>
        )}
      </td>
    </tr>
  )
}

/**
 * One server (a kind at an address) with its models, one line each: the step, the number, how long the
 * measuring took and when. The box at the head picks all its models for a run.
 */
const ServerSection: React.FC<{
  server: BenchServer
  selected: ReadonlySet<string>
  onSelect: (ids: string[], on: boolean) => void
  onMeasure: (row: BenchRow) => void
  running: boolean
  nowMs: number
}> = ({ server, selected, onSelect, onMeasure, running, nowMs }) => {
  const { t } = useTranslation()
  const headingId = useId()
  const tally = tallyOf(server.rows)
  const pickable = server.rows.flatMap((row) => (row.id === null ? [] : [row.id]))
  const picked = pickable.filter((id) => selected.has(id)).length
  const kindLabel = t(`admin.kinds.services.${server.service}.label`, server.service)
  const parts = [
    t('admin.benchmark.server.models', { count: server.rows.length }),
    tally.grades.D > 0 ? t('admin.benchmark.server.slow', { count: tally.grades.D }) : null,
    tally.failed > 0 ? t('admin.benchmark.server.failed', { count: tally.failed }) : null,
    tally.unmeasured > 0 ? t('admin.benchmark.server.unmeasured', { count: tally.unmeasured }) : null,
  ].filter((part): part is string => part !== null)
  return (
    <article className={`panel ${styles.server}`} aria-labelledby={headingId}>
      <header className={styles.head}>
        {pickable.length > 0 && (
          <input
            type="checkbox"
            checked={picked === pickable.length}
            ref={(el) => { if (el) el.indeterminate = picked > 0 && picked < pickable.length }}
            aria-label={t('admin.benchmark.server.select', { name: kindLabel })}
            onChange={(event) => onSelect(pickable, event.target.checked)}
          />
        )}
        <h4 id={headingId} className={styles.title}><KindMark service={server.service} size={18} /> {kindLabel}</h4>
        <span className={`ui-text-ellipsis ${styles.url}`} title={urlText(server.url)}>{urlText(server.url)}</span>
        <PlaceTag place={server.reach} />
        <span className={styles.tally}>{parts.join(' · ')}</span>
      </header>
      <table className={styles.table}>
        <thead>
          <tr>
            <th scope="col"><span className={styles.srOnly}>{t('admin.benchmark.columns.pick')}</span></th>
            <th scope="col">{t('admin.benchmark.columns.model')}</th>
            <th scope="col">{t('admin.benchmark.columns.grade')}</th>
            <th scope="col">{t('admin.benchmark.columns.result')}</th>
            <th scope="col">{t('admin.benchmark.columns.took')}</th>
            <th scope="col">{t('admin.benchmark.columns.when')}</th>
            <th scope="col"><span className={styles.srOnly}>{t('admin.benchmark.columns.action')}</span></th>
          </tr>
        </thead>
        <tbody>
          {server.rows.map((row, index) => (
            <BenchRowLine
              key={`${row.id}|${index}`}
              row={row}
              selected={row.id !== null && selected.has(row.id)}
              onSelect={(on) => row.id !== null && onSelect([row.id], on)}
              onMeasure={() => onMeasure(row)}
              running={running}
              nowMs={nowMs}
            />
          ))}
        </tbody>
      </table>
    </article>
  )
}

export default ServerSection
