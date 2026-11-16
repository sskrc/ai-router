import { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Plus, RefreshCw, RotateCcw, Save, TriangleAlert } from 'lucide-react'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import { KindPickerDialog } from '../../kinds/KindPicker'
import AddServerDialog from './editor/AddServerDialog'
import GroupOverview from './editor/GroupOverview'
import RemovalDialog from './editor/RemovalDialog'
import ServerCard from './editor/ServerCard'
import UnloadDialog from './editor/UnloadDialog'
import { groupsOf, newRow, rowName } from './editor/endpointRows'
import type { ServiceChangeNotice } from './editor/endpointRows'
import type { BackendRow } from './editor/kinds'
import { SERVICE_KINDS, kindOf } from './editor/kinds'
import { changeServerKind, isDiscoverable, modelName, referencesOf, removedRows, rowsOf, serverLabel, serversNeedingKey, serversOf } from './editor/serverModel'
import type { RemovalReference } from './editor/serverModel'
import { AdminApiError } from '../../api/client'
import type { EndpointsAnswer, SavedEndpoints } from '../../api/types'
import ErrorNote from '../../components/ErrorNote'
import { useLoad } from '../../components/useLoad'
import { useSession } from '../../SessionContext'
import { REFRESH_EVERY_MS } from '../../refresh'
import { addKindOf, hrefOf } from '../../hashTab'
import { useReportUnsaved } from '../../UnsavedContext'
import { isChanged, statusesById } from './endpointsDraft'
import styles from './EndpointsScreen.module.css'

/** What changing a server's kind did, kept so it can be undone: the rows as they were. */
type OpenNotices = Record<string, { notices: ServiceChangeNotice[]; before: BackendRow[] }>

/** What the kind picker is open for: a new server, or the kind of the server with this key. */
type Picking = { mode: 'add' } | { mode: 'change'; key: string }

/** A save held for the person's word because it takes out rows that something names. */
type Review = { removed: number; references: RemovalReference[]; lookupFailed: boolean }

/**
 * The servers: where each AI server runs, with its state, and the models it serves. A chat server is one card
 * with a row per model (the router still holds one row per model; the card shows the rows that share a kind, an
 * address and a key as one server); any other kind is a card with the one row. The row editor is `./editor`; this
 * screen is the loading, the state of each server, and the one Save that replaces the table. A key is never shown:
 * a row that has one shows it set, and saved as it is shown it keeps it. The page keeps this screen mounted
 * (hidden) when another is shown, so edits not saved survive the move (`active` says whether it is the one shown);
 * it asks for the state only while it is shown.
 */
const EndpointsScreen: React.FC<{ active: boolean }> = ({ active }) => {
  const { t } = useTranslation()
  const { api } = useSession()
  const [reload, setReload] = useState(0)
  const first = useLoad<EndpointsAnswer>(useCallback((signal: AbortSignal) => api.endpoints(signal), [api]), reload)
  const [polled, setPolled] = useState(0)
  const latest = useLoad<EndpointsAnswer>(useCallback((signal: AbortSignal) => api.endpoints(signal), [api]), polled)
  useEffect(() => {
    if (!active) return undefined
    const every = setInterval(() => setPolled((n) => n + 1), REFRESH_EVERY_MS)
    return () => clearInterval(every)
  }, [active])

  // What the router has, what the form holds, and which answer they came from.
  const [loadedFrom, setLoadedFrom] = useState<EndpointsAnswer>()
  const [saved, setSaved] = useState<AiEndpoint[]>([])
  const [rows, setRows] = useState<AiEndpoint[]>([])
  const [outcome, setOutcome] = useState<SavedEndpoints>()
  const [error, setError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)
  // A newer answer replaces the form unless the form holds edits: they are kept until saved or undone.
  if (first.data && first.data !== loadedFrom && !isChanged(rows, saved)) {
    setLoadedFrom(first.data)
    setSaved(first.data.rows)
    setRows(first.data.rows)
  }

  const [open, setOpen] = useState<Set<string>>(() => new Set())
  const [openModels, setOpenModels] = useState<Set<string>>(() => new Set())
  const [notices, setNotices] = useState<OpenNotices>({})
  const [picking, setPicking] = useState<Picking>()
  const [adding, setAdding] = useState<string>()
  const [unloading, setUnloading] = useState<BackendRow>()
  const [review, setReview] = useState<Review>()

  const statuses = statusesById((latest.data ?? first.data)?.status ?? [])
  const changed = isChanged(rows, saved)
  useReportUnsaved('endpoints', changed)
  const servers = serversOf(rows)
  const needKey = serversNeedingKey(rows, servers, saved)
  const serviceLabel = (service: string) => t(`admin.kinds.services.${service}.label`, service)
  const groups = groupsOf(rows)
  // A GPU's servers by name, once each (a server with ten models is one).
  const serversOfGroup = (name: string) => servers.flatMap((server) => (rows[server.indices[0]].group.trim() === name ? [serverLabel(rows[server.indices[0]], serviceLabel(server.service))] : []))
  const describeGroup = (name: string) => serversOfGroup(name).join('・')
  const toggleIn = (setter: React.Dispatch<React.SetStateAction<Set<string>>>) => (key: string) =>
    setter((previous) => {
      const next = new Set(previous)
      if (next.has(key)) next.delete(key)
      else next.add(key)
      return next
    })

  const save = async () => {
    setReview(undefined)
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

  // Taking rows out is asked about when a model set or a token's rules still name them; saving goes on from the answer.
  const requestSave = async () => {
    const gone = removedRows(saved, rows)
    if (gone.length === 0) {
      await save()
      return
    }
    setBusy(true)
    setError(undefined)
    try {
      const [bundles, tokens] = await Promise.all([api.bundles(), api.tokens()])
      const references = referencesOf(gone, bundles.bundles, tokens.tokens)
      if (references.length === 0) {
        await save()
        return
      }
      setReview({ removed: gone.length, references, lookupFailed: false })
    } catch {
      setReview({ removed: gone.length, references: [], lookupFailed: true })
    } finally {
      setBusy(false)
    }
  }

  const revert = () => {
    setRows(saved)
    setNotices({})
    setError(undefined)
  }

  // A chat server is added with its models (fetched and checked); any other kind is one row.
  const startAdd = (service: string) => {
    if (isDiscoverable(service)) {
      setAdding(service)
    } else {
      const row = newRow(service, SERVICE_KINDS)
      setRows([...rows, row])
      if (row.id) setOpen((previous) => new Set(previous).add(row.id as string))
    }
  }

  // `#/endpoints/add/<kind>` (the docs' "add this kind") opens the add step for that kind. The address is read when the
  // screen opens or the address changes and is put back to the screen's own; the step starts once the table is loaded
  // (a row added before it would keep the form from taking the router's rows).
  const [wantedKind, setWantedKind] = useState(() => addKindOf(window.location.hash))
  useEffect(() => {
    const take = () => {
      const wanted = addKindOf(window.location.hash)
      if (wanted === undefined) return
      window.history.replaceState(null, '', hrefOf('endpoints'))
      setWantedKind(wanted)
    }
    take()
    window.addEventListener('hashchange', take)
    return () => window.removeEventListener('hashchange', take)
  }, [])
  if (wantedKind !== undefined && first.data) {
    setWantedKind(undefined)
    if (kindOf(SERVICE_KINDS, wantedKind)) startAdd(wantedKind)
  }

  const pickedServer = picking?.mode === 'change' ? servers.find((server) => server.key === picking.key) : undefined
  const addingKind = adding ? kindOf(SERVICE_KINDS, adding) : undefined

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
          <GroupOverview groups={groups.map((group) => ({ name: group.name, servers: serversOfGroup(group.name) }))} />
          <div className={`panel ${styles.rows}`}>
            {servers.map((server, at) => (
              <ServerCard
                key={server.key}
                api={api}
                idPrefix={`ai-server-${at}`}
                server={server}
                rows={rows}
                saved={saved}
                kind={kindOf(SERVICE_KINDS, server.service)}
                statuses={statuses}
                disabled={busy}
                open={open.has(server.key)}
                onToggle={() => toggleIn(setOpen)(server.key)}
                openModels={openModels}
                onToggleModel={toggleIn(setOpenModels)}
                onRows={setRows}
                onRemove={() => setRows(rows.filter((_, index) => !server.indices.includes(index)))}
                onChangeKind={() => setPicking({ mode: 'change', key: server.key })}
                onUnload={setUnloading}
                notices={notices[server.key]?.notices ?? []}
                onUndo={() => {
                  const before = notices[server.key]?.before ?? []
                  setRows(rows.map((one) => before.find((was) => was.id !== undefined && was.id === one.id) ?? one))
                  setNotices((previous) => {
                    const next = { ...previous }
                    delete next[server.key]
                    return next
                  })
                }}
                keyNeeded={needKey.has(server.key)}
                groups={groups}
                describeGroup={describeGroup}
              />
            ))}
            {rows.length === 0 && <p className={styles.empty}>{t('admin.endpoints.empty')}</p>}
          </div>
          <div className={styles.add}>
            <button type="button" className="ui-outline-action" disabled={busy} onClick={() => setPicking({ mode: 'add' })}>
              <Plus size={16} aria-hidden="true" /> {t('rowEditor.row.add')}
            </button>
          </div>
        </>
      )}

      {error && <ErrorNote error={error} />}
      {outcome && !changed && (
        <div className={styles.saved} role="status">
          {t('admin.endpoints.saved', { count: outcome.imported.rows, servers: serversOf(outcome.rows).length })}
          {outcome.bundles_losing_rows.length > 0 && (
            <p className={styles.warning}>
              <TriangleAlert size={14} aria-hidden="true" />
              {t('admin.endpoints.bundlesLosing', { bundles: outcome.bundles_losing_rows.map((lost) => `${lost.bundle} (${lost.missing.join(', ')})`).join('・') })}
            </p>
          )}
        </div>
      )}

      {picking && (
        <KindPickerDialog
          title={t(picking.mode === 'add' ? 'admin.kinds.picker.addTitle' : 'admin.kinds.picker.changeTitle')}
          current={pickedServer?.service}
          onClose={() => setPicking(undefined)}
          onPick={(service) => {
            if (picking.mode === 'add') {
              startAdd(service)
            } else if (pickedServer && pickedServer.service !== service) {
              const before = rowsOf(rows, pickedServer)
              const done = changeServerKind(rows, pickedServer, service)
              setRows(done.rows)
              setNotices((previous) => ({ ...previous, [pickedServer.key]: { notices: done.notices, before } }))
            }
            setPicking(undefined)
          }}
        />
      )}

      {addingKind && (
        <AddServerDialog
          api={api}
          kind={addingKind}
          groups={groups}
          describeGroup={describeGroup}
          onClose={() => setAdding(undefined)}
          onAdd={(added) => {
            setRows([...rows, ...added])
            const key = added[0]?.id
            if (key) setOpen((previous) => new Set(previous).add(key))
            setAdding(undefined)
          }}
        />
      )}

      {unloading?.id && (
        <UnloadDialog
          api={api}
          rowId={unloading.id}
          name={modelName(unloading) || rowName(unloading, serviceLabel(unloading.service))}
          onClose={(asked) => {
            setUnloading(undefined)
            if (asked) setPolled((n) => n + 1)
          }}
        />
      )}

      {review && (
        <RemovalDialog removed={review.removed} references={review.references} lookupFailed={review.lookupFailed}
          onCancel={() => setReview(undefined)} onSave={() => void save()} />
      )}

      <div className={styles.bar} role="group" aria-label={t('admin.endpoints.saveBar')}>
        <span className={styles.barText} aria-live="polite">
          {needKey.size > 0 ? t('admin.servers.keyNeededBar') : changed ? t('admin.endpoints.changed') : t('admin.endpoints.unchanged')}
        </span>
        <button type="button" className="ui-secondary-action" disabled={!changed || busy} onClick={revert}>
          <RotateCcw size={16} aria-hidden="true" /> {t('admin.endpoints.revert')}
        </button>
        <button type="button" className="ui-primary-action" disabled={!changed || busy || rows.length === 0 || needKey.size > 0} aria-busy={busy} onClick={() => void requestSave()}>
          <Save size={16} aria-hidden="true" /> {t('admin.endpoints.save')}
        </button>
      </div>
    </section>
  )
}

export default EndpointsScreen
