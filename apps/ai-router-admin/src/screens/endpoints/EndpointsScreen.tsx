import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Plus, RefreshCw, RotateCcw, Save, TriangleAlert } from 'lucide-react'
import type { AiEndpoint } from '@rag-web/types/settings.generated'
import SelectMenu from '@rag-system/ui-kit/components/SelectMenu'
import type { SelectMenuOption } from '@rag-system/ui-kit/components/SelectMenu'
import BackendRowCard, { BackendRowsHead } from '@rag-web/components/Config/AiBackends/BackendRowCard'
import GroupOverview from '@rag-web/components/Config/AiBackends/GroupOverview'
import { changeService, groupsOf, newRow, rowName } from '@rag-web/components/Config/AiBackends/endpointRows'
import type { ServiceChangeNotice } from '@rag-web/components/Config/AiBackends/endpointRows'
import type { BackendRow } from '@rag-web/components/Config/AiBackends/kinds'
import { kindOf } from '@rag-web/components/Config/AiBackends/kinds'
import { nextSort, sortedIndices } from '@rag-web/components/Config/AiBackends/rowOrder'
import type { RowSort } from '@rag-web/components/Config/AiBackends/rowOrder'
import { iconOf } from '@rag-web/components/Config/AiBackends/serviceIcons'
import { AdminApiError } from '../../api/client'
import type { EndpointsAnswer, SavedEndpoints } from '../../api/types'
import ErrorNote from '../../components/ErrorNote'
import { useLoad } from '../../components/useLoad'
import { useSession } from '../../SessionContext'
import { ROUTER_KINDS, isChanged, statusesById } from './endpointsDraft'
import styles from './EndpointsScreen.module.css'

/** How often the rows' state is asked again, as often as the router's own round (liveness.rs). */
const STATUS_EVERY_MS = 15_000

type OpenNotices = Record<string, { notices: ServiceChangeNotice[]; before: BackendRow }>

/**
 * The endpoint table: where each AI service runs, with its state. The row
 * editor is the web app's, which this screen reuses (its translations too);
 * what is the router's is the loading, the state of each row, and the one
 * Save that replaces the table. A row's key is never shown: a row that has one
 * shows it set, and saved as it is shown it keeps it.
 */
const EndpointsScreen: React.FC = () => {
  const { t } = useTranslation()
  const { api } = useSession()
  const [reload, setReload] = useState(0)
  const first = useLoad<EndpointsAnswer>(useCallback((signal: AbortSignal) => api.endpoints(signal), [api]), reload)
  const [polled, setPolled] = useState(0)
  const latest = useLoad<EndpointsAnswer>(useCallback((signal: AbortSignal) => api.endpoints(signal), [api]), polled)
  useEffect(() => {
    const every = setInterval(() => setPolled((n) => n + 1), STATUS_EVERY_MS)
    return () => clearInterval(every)
  }, [])

  // What the router has, what the form holds, and which answer they came from.
  const [loadedFrom, setLoadedFrom] = useState<EndpointsAnswer>()
  const [saved, setSaved] = useState<AiEndpoint[]>([])
  const [rows, setRows] = useState<AiEndpoint[]>([])
  const [outcome, setOutcome] = useState<SavedEndpoints>()
  const [error, setError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)
  if (first.data && first.data !== loadedFrom) {
    setLoadedFrom(first.data)
    setSaved(first.data.rows)
    setRows(first.data.rows)
  }

  const [open, setOpen] = useState<Set<string>>(() => new Set())
  const [sort, setSort] = useState<RowSort>(null)
  const [notices, setNotices] = useState<OpenNotices>({})

  const statuses = statusesById((latest.data ?? first.data)?.status ?? [])
  const statusOfRow = (row: BackendRow) => (row.id ? statuses.get(row.id) : undefined)
  const changed = isChanged(rows, saved)
  const groups = groupsOf(rows)
  const serviceLabel = (service: string) => t(`settings.aiBackends.services.${service}.label`, service)
  const nameOf = (index: number) => rowName(rows[index], serviceLabel(rows[index].service))
  const describeGroup = (name: string) => (groups.find((group) => group.name === name)?.members ?? []).map(nameOf).join('・')
  const serviceOptions: SelectMenuOption[] = ROUTER_KINDS.map((kind) => ({
    value: kind.service,
    icon: iconOf(kind.service, kind.family),
    label: serviceLabel(kind.service),
    meta: t(`settings.aiBackends.services.${kind.service}.meta`, ''),
  }))
  const toggle = (key: string) =>
    setOpen((previous) => {
      const next = new Set(previous)
      if (next.has(key)) next.delete(key)
      else next.add(key)
      return next
    })

  const save = async () => {
    setBusy(true)
    setError(undefined)
    try {
      const answer = await api.saveEndpoints(rows)
      setOutcome(answer)
      setSaved(answer.rows)
      setRows(answer.rows)
      setNotices({})
      setReload((n) => n + 1)
    } catch (caught) {
      setError(caught instanceof AdminApiError ? caught : new AdminApiError(0, 'unreachable'))
    } finally {
      setBusy(false)
    }
  }

  const revert = () => {
    setRows(saved)
    setNotices({})
    setError(undefined)
  }

  return (
    <section className={styles.screen} aria-labelledby="endpoints-title">
      <div className={styles.head}>
        <div>
          <h2 id="endpoints-title" className={styles.title}>{t('admin.endpoints.title')}</h2>
          <p className={styles.lead}>{t('admin.endpoints.lead')}</p>
        </div>
        <button type="button" className="ui-icon-button" aria-label={t('admin.common.refresh')} title={t('admin.common.refresh')} onClick={() => setPolled((n) => n + 1)}>
          <RefreshCw size={16} aria-hidden="true" />
        </button>
      </div>

      {first.error && <ErrorNote error={first.error} />}
      {!first.data && !first.error && <p className="ui-loading-note">{t('admin.common.loading')}</p>}

      {first.data && (
        <>
          <GroupOverview groups={groups} nameOf={nameOf} />
          <div className={`glass ${styles.rows}`}>
            <BackendRowsHead live benchmark={false} sort={sort} onSort={(column) => setSort((previous) => nextSort(previous, column))} />
            {sortedIndices(rows, sort, nameOf, statusOfRow).map((index) => {
              const row = rows[index]
              const key = row.id ?? `${row.service}|${row.url}|${index}`
              const onPatch = (patch: Partial<BackendRow>, drop: (keyof BackendRow)[] = []) => {
                const merged: BackendRow = { ...row, ...patch }
                for (const field of drop) delete merged[field]
                setRows(rows.map((one, at) => (at === index ? merged : one)))
              }
              return (
                <BackendRowCard
                  key={key}
                  idPrefix={`ai-row-${index}`}
                  row={row}
                  kind={kindOf(ROUTER_KINDS, row.service)}
                  status={statusOfRow(row)}
                  live
                  benchmark={false}
                  disabled={busy}
                  open={open.has(key)}
                  onToggle={() => toggle(key)}
                  onRemove={() => setRows(rows.filter((_, at) => at !== index))}
                  onPatch={onPatch}
                  notices={notices[key]?.notices ?? []}
                  onUndo={() => {
                    const before = notices[key]?.before
                    if (before) setRows(rows.map((one, at) => (at === index ? before : one)))
                    setNotices((previous) => {
                      const next = { ...previous }
                      delete next[key]
                      return next
                    })
                  }}
                  serviceOptions={serviceOptions}
                  groups={groups}
                  describeGroup={describeGroup}
                  onServiceChange={(service) => {
                    // The router has no assignments (the web app's "uses"): a bundle is what picks rows.
                    const changedRow = changeService(row, service, ROUTER_KINDS, {})
                    setRows(rows.map((one, at) => (at === index ? changedRow.row : one)))
                    setNotices((previous) => ({ ...previous, [key]: { notices: changedRow.notices, before: row } }))
                  }}
                />
              )
            })}
            {rows.length === 0 && <p className={styles.empty}>{t('admin.endpoints.empty')}</p>}
          </div>
          <div className={styles.add}>
            <SelectMenu
              value=""
              icon={Plus}
              options={serviceOptions}
              disabled={busy}
              placeholder={t('settings.aiBackends.row.add')}
              ariaLabel={t('settings.aiBackends.row.add')}
              onChange={(service) => {
                const row = newRow(service, ROUTER_KINDS)
                setRows([...rows, row])
                if (row.id) setOpen((previous) => new Set(previous).add(row.id as string))
              }}
            />
          </div>
        </>
      )}

      {error && <ErrorNote error={error} />}
      {outcome && !changed && (
        <div className={styles.saved} role="status">
          {t('admin.endpoints.saved', { count: outcome.imported.rows })}
          {outcome.bundles_losing_rows.length > 0 && (
            <p className={styles.warning}>
              <TriangleAlert size={14} aria-hidden="true" />
              {t('admin.endpoints.bundlesLosing', { bundles: outcome.bundles_losing_rows.map((lost) => `${lost.bundle} (${lost.missing.join(', ')})`).join('・') })}
            </p>
          )}
        </div>
      )}

      <div className={styles.bar} role="group" aria-label={t('admin.endpoints.saveBar')}>
        <span className={styles.barText} aria-live="polite">{changed ? t('admin.endpoints.changed') : t('admin.endpoints.unchanged')}</span>
        <button type="button" className="ui-secondary-action" disabled={!changed || busy} onClick={revert}>
          <RotateCcw size={16} aria-hidden="true" /> {t('admin.endpoints.revert')}
        </button>
        <button type="button" className="ui-primary-action" disabled={!changed || busy || rows.length === 0} aria-busy={busy} onClick={() => void save()}>
          <Save size={16} aria-hidden="true" /> {t('admin.endpoints.save')}
        </button>
      </div>
    </section>
  )
}

export default EndpointsScreen
