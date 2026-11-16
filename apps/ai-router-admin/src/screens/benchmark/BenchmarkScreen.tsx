import { useId, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { ChevronDown, ChevronRight, Gauge, RefreshCw, TriangleAlert } from 'lucide-react'
import { AdminApiError } from '../../api/client'
import SelectMenu from '../../components/SelectMenu'
import type { SelectMenuOption } from '../../components/SelectMenu'
import { errorKey } from '../../components/errorText'
import { REFRESH_EVERY_MS } from '../../refresh'
import { useSession } from '../../SessionContext'
import { timeText } from '../dashboard/format'
import { allTargets, arrange, benchRowsOf, categoriesOf, costlyOf, defaultTargets, hasCost, idsOf, isFiltering, measuringRow, NO_FILTER, ORDERS, prune, serversOf, tallyOf } from './benchmarkView'
import type { BenchRow, CategoryFilter, Costly, Filter, GradeFilter, Order, ShowFilter } from './benchmarkView'
import CostDialog from './CostDialog'
import GradeBadge from './GradeBadge'
import GradeGuide from './GradeGuide'
import { GRADES } from './grades'
import RunPanel from './RunPanel'
import ServerSection from './ServerSection'
import { useBenchmarkData } from './useBenchmarkData'
import styles from './BenchmarkScreen.module.css'

/** A run waiting for a yes: the rows it would measure and what they cost. */
interface Pending {
  rows: BenchRow[]
  costly: Costly
}

const asError = (error: unknown): AdminApiError => (error instanceof AdminApiError ? error : new AdminApiError(0, 'unreachable'))

/**
 * The benchmark: which model is fast, which is slow, and which could not be measured. A run is started from the
 * top (the default rows, the rows ticked, or everything including what is billed or heavy after a question) and
 * its progress replaces the buttons; below, every server with its models and, per model, the step, the number, how
 * long the measuring took and when. The router keeps the latest result of each row, so the table is what it
 * says now.
 */
const BenchmarkScreen: React.FC = () => {
  const { t, i18n } = useTranslation()
  const { api } = useSession()
  const { endpoints, benchmarks, refreshing, refresh } = useBenchmarkData(api)
  const guideId = useId()
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set())
  const [includeCostly, setIncludeCostly] = useState(false)
  const [pending, setPending] = useState<Pending | null>(null)
  const [starting, setStarting] = useState(false)
  const [startError, setStartError] = useState<AdminApiError | null>(null)
  const [alreadyRunning, setAlreadyRunning] = useState(false)
  const [cancelledRun, setCancelledRun] = useState<string | null>(null)
  const [cancelError, setCancelError] = useState<AdminApiError | null>(null)
  const [guideOpen, setGuideOpen] = useState(false)
  const [filter, setFilter] = useState<Filter>(NO_FILTER)
  const [order, setOrder] = useState<Order>('table')

  const running = benchmarks.data?.running === true
  const progress = benchmarks.data?.progress
  const rows = useMemo(
    () => benchRowsOf(endpoints.data?.rows ?? [], endpoints.data?.status ?? [], benchmarks.data?.results ?? [], progress, (service) => t(`admin.kinds.services.${service}.label`, service)),
    [endpoints.data, benchmarks.data, progress, t],
  )
  const servers = useMemo(() => serversOf(rows), [rows])
  const shown = useMemo(() => arrange(servers, filter, order), [servers, filter, order])
  const live = useMemo(() => prune(selected, rows), [selected, rows])
  const tally = tallyOf(rows)
  const targets = includeCostly ? allTargets(rows) : defaultTargets(rows)
  const measuring = measuringRow(rows, progress)
  const failed = [
    { name: 'endpoints', source: endpoints },
    { name: 'benchmarks', source: benchmarks },
  ].filter(({ source }) => source.error)
  const loadingFirst = !endpoints.data && !benchmarks.data && failed.length === 0
  /** "3 hours ago" is counted from the answer the table shows, not from the clock of each draw. */
  const nowMs = benchmarks.at ?? 0

  const run = async (chosen: readonly BenchRow[]) => {
    setStarting(true)
    setStartError(null)
    setAlreadyRunning(false)
    setCancelError(null)
    try {
      await api.startBenchmark(idsOf(chosen))
      setSelected(new Set())
      setPending(null)
    } catch (error) {
      setPending(null)
      if (error instanceof AdminApiError && error.code === 'benchmark_running') setAlreadyRunning(true)
      else setStartError(asError(error))
    } finally {
      setStarting(false)
      refresh()
    }
  }

  /** Measure these rows: straight away if they cost nothing, else after the question. */
  const begin = (chosen: BenchRow[]) => {
    const costly = costlyOf(chosen)
    if (hasCost(costly)) setPending({ rows: chosen, costly })
    else void run(chosen)
  }

  const cancel = async () => {
    setCancelError(null)
    setCancelledRun(progress?.run_id ?? '')
    try {
      await api.cancelBenchmark()
    } catch (error) {
      setCancelledRun(null)
      setCancelError(asError(error))
    } finally {
      refresh()
    }
  }

  const select = (ids: string[], on: boolean) => {
    const next = new Set(selected)
    for (const id of ids) {
      if (on) next.add(id)
      else next.delete(id)
    }
    setSelected(next)
  }

  const categoryOptions: SelectMenuOption<CategoryFilter>[] = [
    { value: 'all', label: t('admin.benchmark.filter.all') },
    ...categoriesOf(rows).map((category) => ({ value: category, label: t(`admin.kinds.categories.${category}.label`) })),
  ]
  const gradeOptions: SelectMenuOption<GradeFilter>[] = [
    { value: 'all', label: t('admin.benchmark.filter.all') },
    ...GRADES.map((grade) => ({ value: grade, label: `${grade}  ${t(`admin.benchmark.badge.${grade}`)}` })),
    { value: 'none', label: t('admin.benchmark.badge.none') },
  ]
  const showOptions: SelectMenuOption<ShowFilter>[] = (['all', 'failed', 'unmeasured'] as const).map((value) => ({ value, label: t(`admin.benchmark.filter.show.${value}`) }))
  const orderOptions: SelectMenuOption<Order>[] = ORDERS.map((value) => ({ value, label: t(`admin.benchmark.order.${value}.label`), meta: t(`admin.benchmark.order.${value}.meta`) }))

  return (
    <section className={styles.screen} aria-labelledby="benchmark-title">
      <header>
        <h2 id="benchmark-title" className={styles.title}><Gauge size={24} aria-hidden="true" /> {t('admin.benchmark.title')}</h2>
        <p className={styles.lead}>{t('admin.benchmark.lead')}</p>
      </header>

      {failed.length > 0 && (
        <div className={styles.failure} role="alert">
          <TriangleAlert size={18} aria-hidden="true" className={styles.failureIcon} />
          <div className={styles.failureText}>
            <strong>{t('admin.benchmark.failedTitle')}</strong>
            <ul>
              {failed.map(({ name, source }) => (
                <li key={name}>
                  {t(`admin.benchmark.sources.${name}`)}: {source.error ? t(errorKey(source.error)) : ''}{' '}
                  {source.at === undefined ? t('admin.benchmark.failedNone') : t('admin.benchmark.failedShowing', { time: timeText(source.at, i18n.language) })}
                </li>
              ))}
            </ul>
          </div>
        </div>
      )}
      {loadingFirst && <p className="ui-loading-note">{t('admin.common.loading')}</p>}

      {benchmarks.data && endpoints.data && (
        <>
          <RunPanel
            running={running}
            progress={progress}
            measuring={measuring}
            targetCount={targets.length}
            includeCostly={includeCostly}
            onIncludeCostly={setIncludeCostly}
            selectedCount={live.size}
            starting={starting}
            startError={startError}
            alreadyRunning={alreadyRunning}
            cancelling={running && cancelledRun !== null && cancelledRun === (progress?.run_id ?? '')}
            cancelError={cancelError}
            onStart={() => begin(targets)}
            onStartSelected={() => begin(rows.filter((row) => row.id !== null && live.has(row.id)))}
            onClearSelection={() => setSelected(new Set())}
            onCancel={() => void cancel()}
          />

          <section className={styles.results} aria-labelledby="benchmark-results">
            <div className={styles.resultsHead}>
              <h3 id="benchmark-results" className={styles.heading}>{t('admin.benchmark.results')}</h3>
              <button type="button" className="ui-outline-action" aria-expanded={guideOpen} aria-controls={guideId} onClick={() => setGuideOpen((open) => !open)}>
                {guideOpen ? <ChevronDown size={14} aria-hidden="true" /> : <ChevronRight size={14} aria-hidden="true" />} {t('admin.benchmark.guide.open')}
              </button>
              <button type="button" className={`ui-outline-action ${styles.reload}`} disabled={refreshing} aria-busy={refreshing} onClick={refresh}>
                <RefreshCw size={14} aria-hidden="true" /> {t(refreshing ? 'admin.benchmark.refreshing' : 'admin.benchmark.refreshNow')}
              </button>
              <span className={styles.every}>{t('admin.benchmark.every', { seconds: running ? REFRESH_EVERY_MS / 1000 : (REFRESH_EVERY_MS * 6) / 1000 })}</span>
            </div>
            {guideOpen && <GradeGuide id={guideId} />}

            {rows.length === 0 ? (
              <p className={`panel ${styles.empty}`}>{t('admin.benchmark.noRows')}</p>
            ) : (
              <>
                <ul className={styles.tally} aria-label={t('admin.benchmark.tally.label')}>
                  {GRADES.map((grade) => (
                    <li key={grade}><GradeBadge kind={grade} count={tally.grades[grade]} /></li>
                  ))}
                  {tally.ungraded > 0 && <li><GradeBadge kind="none" count={tally.ungraded} /></li>}
                  <li><GradeBadge kind="failed" count={tally.failed} /></li>
                  <li><GradeBadge kind="unmeasured" count={tally.unmeasured} /></li>
                  {tally.skipped > 0 && <li><GradeBadge kind="skipped" count={tally.skipped} /></li>}
                </ul>

                <div className={styles.controls}>
                  <div className={styles.control}>
                    <label className="ui-field-label" htmlFor="benchmark-filter-category">{t('admin.benchmark.filter.category')}</label>
                    <SelectMenu id="benchmark-filter-category" value={filter.category} options={categoryOptions} onChange={(category) => setFilter({ ...filter, category })} />
                  </div>
                  <div className={styles.control}>
                    <label className="ui-field-label" htmlFor="benchmark-filter-grade">{t('admin.benchmark.filter.grade')}</label>
                    <SelectMenu id="benchmark-filter-grade" value={filter.grade} options={gradeOptions} onChange={(grade) => setFilter({ ...filter, grade })} />
                  </div>
                  <div className={styles.control}>
                    <label className="ui-field-label" htmlFor="benchmark-filter-show">{t('admin.benchmark.filter.showLabel')}</label>
                    <SelectMenu id="benchmark-filter-show" value={filter.show} options={showOptions} onChange={(show) => setFilter({ ...filter, show })} />
                  </div>
                  <div className={styles.control}>
                    <label className="ui-field-label" htmlFor="benchmark-order">{t('admin.benchmark.orderLabel')}</label>
                    <SelectMenu id="benchmark-order" value={order} options={orderOptions} onChange={setOrder} />
                  </div>
                  {isFiltering(filter) && (
                    <button type="button" className={`ui-outline-action ${styles.clear}`} onClick={() => setFilter(NO_FILTER)}>{t('admin.benchmark.filter.clear')}</button>
                  )}
                </div>

                {shown.length === 0 ? (
                  <p className={`panel ${styles.empty}`}>{t('admin.benchmark.noMatch')}</p>
                ) : (
                  <div className={styles.servers}>
                    {shown.map((server) => (
                      <ServerSection key={server.key} server={server} selected={live} onSelect={select} onMeasure={(row) => begin([row])} running={running || starting} nowMs={nowMs} />
                    ))}
                  </div>
                )}
                <p className={styles.footnote}>{t('admin.benchmark.footnote')}</p>
              </>
            )}
          </section>
        </>
      )}

      {pending && <CostDialog costly={pending.costly} total={pending.rows.length} busy={starting} onCancel={() => setPending(null)} onConfirm={() => void run(pending.rows)} />}
    </section>
  )
}

export default BenchmarkScreen
