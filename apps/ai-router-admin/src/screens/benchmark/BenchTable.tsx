import { useTranslation } from 'react-i18next'
import { Play } from 'lucide-react'
import { KindMark } from '../../kinds/KindMark'
import { hostOf } from '../endpoints/editor/endpointRows'
import { agoText, dateTimeText, durationText, metricText } from './benchmarkFormat'
import { errorWordsKey } from './benchmarkView'
import type { BenchRow } from './benchmarkView'
import GradeBadge from './GradeBadge'
import type { BadgeKind } from './GradeBadge'
import { UNIT_AFTER, limitNumber, limitOf, scaleOf } from './grades'
import styles from './BenchTable.module.css'

const badgeOf = (row: BenchRow): BadgeKind => {
  if (row.measuring) return 'measuring'
  if (row.state === 'ok') return row.result?.grade ?? 'none'
  return row.state
}

/** The result in one line: the main number and its name; the other numbers and the summary as its title. A failure says what went wrong, its detail as the title. */
const ResultCell: React.FC<{ row: BenchRow }> = ({ row }) => {
  const { t } = useTranslation()
  const result = row.result
  if (!result) return <span className={styles.quiet}>{t(row.stale ? 'admin.benchmark.row.stale' : 'admin.benchmark.row.neverMeasured')}</span>
  if (result.status === 'failed') {
    const words = errorWordsKey(result.error?.code ?? '')
    const title = [t(`admin.benchmark.errors.${words}.next`), result.error?.message].filter(Boolean).join('\n')
    return <span className={styles.failed} title={title}>{t(`admin.benchmark.errors.${words}.what`)}</span>
  }
  const [main, ...others] = result.metrics
  const title = [...others.map((metric) => {
    const text = metricText(metric, t)
    return `${text.nameKey ? t(text.nameKey) : text.key}: ${text.value}`
  }), result.summary].filter(Boolean).join('\n')
  if (!main) return <span className={styles.quiet} title={title || undefined}>—</span>
  const text = metricText(main, t)
  return (
    <span className={styles.result} title={title || undefined}>
      <span className={styles.value}>{text.value}</span> <span className={styles.metricName}>{text.nameKey ? t(text.nameKey) : text.key}</span>
    </span>
  )
}

/**
 * Every model to measure, one line each, in one table (admin-tables-tokens-benchmark-2026-11-22.md B2): the box to
 * pick it for a run, the model, its kind and server, the step, the number, how long the measuring took, when, and
 * the button to measure it alone. The box at the head picks every line shown.
 */
const BenchTable: React.FC<{
  rows: readonly BenchRow[]
  selected: ReadonlySet<string>
  onSelect: (ids: string[], on: boolean) => void
  onMeasure: (row: BenchRow) => void
  running: boolean
  nowMs: number
}> = ({ rows, selected, onSelect, onMeasure, running, nowMs }) => {
  const { t, i18n } = useTranslation()
  const pickable = rows.flatMap((row) => (row.id === null ? [] : [row.id]))
  const picked = pickable.filter((id) => selected.has(id)).length
  const badgeTitle = (row: BenchRow): string | undefined => {
    const grade = row.result?.grade
    const scale = row.result ? scaleOf(row.result.kind) : undefined
    if (!grade || !scale) return undefined
    const { limit, relation } = limitOf(scale, grade)
    return t('admin.benchmark.badgeTitle', { rule: t(`admin.benchmark.guide.${relation}`, { value: `${limitNumber(limit)}${UNIT_AFTER[scale.metric] ?? ''}` }) })
  }
  return (
    <div className={`panel ${styles.wrap}`} tabIndex={0} role="region" aria-label={t('admin.benchmark.results')}>
      <table className={styles.table}>
        <thead>
          <tr>
            <th scope="col" className={styles.pick}>
              {pickable.length > 0 && (
                <input type="checkbox" checked={picked === pickable.length}
                  ref={(el) => { if (el) el.indeterminate = picked > 0 && picked < pickable.length }}
                  aria-label={t('admin.benchmark.selectShown')} onChange={(event) => onSelect(pickable, event.target.checked)} />
              )}
            </th>
            <th scope="col">{t('admin.benchmark.columns.model')}</th>
            <th scope="col">{t('admin.benchmark.columns.kind')}</th>
            <th scope="col">{t('admin.benchmark.columns.server')}</th>
            <th scope="col">{t('admin.benchmark.columns.grade')}</th>
            <th scope="col">{t('admin.benchmark.columns.result')}</th>
            <th scope="col">{t('admin.benchmark.columns.took')}</th>
            <th scope="col">{t('admin.benchmark.columns.when')}</th>
            <th scope="col"><span className={styles.srOnly}>{t('admin.benchmark.columns.action')}</span></th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row, index) => {
            const kindLabel = t(`admin.kinds.services.${row.service}.label`, row.service)
            const result = row.result
            return (
              <tr key={`${row.id}|${index}`} className={row.state === 'failed' ? styles.rowFailed : undefined} data-state={row.measuring ? 'measuring' : row.state}>
                <td className={styles.pick}>
                  {row.id !== null && (
                    <input type="checkbox" checked={selected.has(row.id)} aria-label={t('admin.benchmark.row.select', { name: row.name })} onChange={(event) => row.id !== null && onSelect([row.id], event.target.checked)} />
                  )}
                </td>
                <th scope="row" className={styles.model}>
                  <span className={styles.name} title={row.name}>{row.name}</span>
                  {row.model && row.model !== row.name && <span className={styles.sub} title={row.model}>{row.model}</span>}
                </th>
                <td><span className={styles.kind}><KindMark service={row.service} size={14} /> {kindLabel}</span></td>
                <td className={styles.mono}>{hostOf(row.url) || '-'}</td>
                <td><GradeBadge kind={badgeOf(row)} title={badgeTitle(row)} /></td>
                <td><ResultCell row={row} /></td>
                <td className={styles.num}>{result ? durationText(result.took_ms) : <span className={styles.quiet}>—</span>}</td>
                <td className={styles.num} title={result ? dateTimeText(result.measured_at, i18n.language) : undefined}>
                  {result ? agoText(result.measured_at, nowMs, i18n.language) : <span className={styles.quiet}>—</span>}
                </td>
                <td className={styles.action}>
                  {row.id !== null && (
                    <button type="button" className="ui-outline-action" disabled={running} title={running ? t('admin.benchmark.row.measureBusy') : undefined} aria-label={t('admin.benchmark.row.measureOne', { name: row.name })} onClick={() => onMeasure(row)}>
                      <Play size={14} aria-hidden="true" /> {t('admin.benchmark.row.measure')}
                    </button>
                  )}
                </td>
              </tr>
            )
          })}
        </tbody>
      </table>
    </div>
  )
}

export default BenchTable
