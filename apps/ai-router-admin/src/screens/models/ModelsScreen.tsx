import { useCallback, useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Plus, RefreshCw, Save, Undo2 } from 'lucide-react'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import { AdminApiError } from '../../api/client'
import type { Bundle, DisabledKind, EndpointsAnswer, SavedEndpoints } from '../../api/types'
import ErrorNote from '../../components/ErrorNote'
import Toast from '../../components/Toast'
import type { ToastMessage } from '../../components/Toast'
import { addKindOf, hrefOf } from '../../hashTab'
import { useSession } from '../../SessionContext'
import RemovalDialog from '../endpoints/editor/RemovalDialog'
import UnloadDialog from '../endpoints/editor/UnloadDialog'
import { groupsOf, rowName } from '../endpoints/editor/endpointRows'
import { SERVICE_KINDS, kindOf } from '../endpoints/editor/kinds'
import { canCheckRow, canUnloadRow, modelName, referencesOf, removedRows, renameInRows, serverLabel, serversNeedingKey, serversOf, takenIds } from '../endpoints/editor/serverModel'
import type { RemovalReference } from '../endpoints/editor/serverModel'
import { isChanged, statusesById } from '../endpoints/endpointsDraft'
import AddModelWizard from './AddModelWizard'
import BundlesSection from './BundlesSection'
import ModelTree from './ModelTree'
import { bundleTreeOf, lastFailures, locate, renameGroup, treeOf } from './modelTree'
import type { Selection } from './modelTree'
import { losesKey, undoable } from './modelsView'
import { useModelsData } from './useModelsData'
import BundlePane from './panes/BundlePane'
import GroupPane from './panes/GroupPane'
import ModelPane from './panes/ModelPane'
import ServerPane from './panes/ServerPane'
import type { RenameProps } from './panes/ApiNameField'
import type { OffProps } from './panes/OffSwitch'
import styles from './ModelsScreen.module.css'

/** A removal held for the person's word: models that something still names, or a key that cannot come back. */
interface Review {
  next: AiEndpoint[]
  removed: AiEndpoint[]
  references: RemovalReference[]
  lookupFailed: boolean
  keyLost: boolean
  message: string
}

const asError = (caught: unknown): AdminApiError => (caught instanceof AdminApiError ? caught : new AdminApiError(0, 'unreachable'))

/**
 * The models screen (admin-tree-2026-11-22.md): a tree of GPU group > server > model on the left, the picked node's
 * settings on the right. Edits in a pane go to one draft of the whole table, saved by the bar at the bottom; the
 * draft is not overwritten by the screen's periodic refresh (only the states are). Adding (the wizard) and removing
 * save at once and offer the undo; a removal that something still names, or that loses a saved key, is asked first.
 * A group, a saved row or a bundle is turned off for a time from its pane, at once, with the undo
 * (disable-switches-2026-11-25.md).
 */
const ModelsScreen: React.FC = () => {
  const { t } = useTranslation()
  const { api } = useSession()
  const { endpoints, bundles, activity, disabled: offState, apply, applyDisabled, reload } = useModelsData(api)
  // `#/models/add/<kind>` (the docs' "add this kind") opens the wizard with the kind set; the address goes back to the screen's own.
  const [adding, setAdding] = useState<{ kind?: string; group?: string } | undefined>(() => {
    const kind = addKindOf(window.location.hash)
    return kind !== undefined && kindOf(SERVICE_KINDS, kind) ? { kind } : undefined
  })
  useEffect(() => {
    if (addKindOf(window.location.hash) !== undefined) window.history.replaceState(null, '', hrefOf('models'))
  }, [])
  const [draft, setDraft] = useState<AiEndpoint[]>()
  const [selection, setSelection] = useState<Selection>()
  const [review, setReview] = useState<Review>()
  const [unloading, setUnloading] = useState<AiEndpoint>()
  const [toast, setToast] = useState<ToastMessage>()
  // The same function on every render: the toast's timer restarts when it changes, and the screen renders again
  // at every refresh (5 s), so a new one each time kept the toast up for good (issue-audit-fixes-2026-11-24.md).
  const closeToast = useCallback(() => setToast(undefined), [])
  const [error, setError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)

  const saved = useMemo(() => endpoints.data?.rows ?? [], [endpoints.data])
  const rows = draft ?? saved
  const dirty = draft !== undefined && isChanged(draft, saved)
  const statuses = useMemo(() => statusesById(endpoints.data?.status ?? []), [endpoints.data])
  const kindLabel = useCallback((service: string) => t(`admin.kinds.services.${service}.label`, service), [t])
  const tree = useMemo(() => treeOf(rows, statuses, kindLabel), [rows, statuses, kindLabel])
  const bundleList = bundles.data?.bundles
  const bundleTree = useMemo(() => (bundleList ? bundleTreeOf(bundleList, saved, statuses, kindLabel) : undefined), [bundleList, saved, statuses, kindLabel])
  const servers = useMemo(() => serversOf(rows), [rows])
  // A new row's id is its name in the API: not one a row (saved, or of the draft) or a bundle has.
  const taken = useMemo(() => takenIds([...saved, ...rows], bundleList?.map((bundle) => bundle.id) ?? []), [saved, rows, bundleList])
  const needKey = serversNeedingKey(rows, servers, saved)
  const groups = groupsOf(rows)
  const describeGroup = (name: string) => servers.flatMap((one) => (rows[one.indices[0]].group.trim() === name ? [serverLabel(rows[one.indices[0]], kindLabel(one.service))] : [])).join('・')
  const failures = lastFailures(activity.data?.entries ?? [])
  const say = useCallback((text: string, action?: ToastMessage['action'], tone?: ToastMessage['tone']) => setToast({ id: Date.now(), text, action, tone }), [])

  // What is picked: the person's pick while it is in the tree, else the first group. A bundle that is gone (removed,
  // or not read yet) leaves the bundles picked.
  const pickedBundle = selection?.kind === 'bundle' ? bundleList?.find((one) => one.id === selection.id) : undefined
  const onBundles = selection?.kind === 'bundles' || selection?.kind === 'bundle'
  const found = onBundles ? undefined : locate(tree, selection)
  const current: Selection | undefined = selection?.kind === 'bundle' && !pickedBundle
    ? { kind: 'bundles' }
    : onBundles || found ? selection : tree[0] ? { kind: 'group', group: tree[0].name } : undefined
  const place = onBundles ? undefined : found ?? locate(tree, current)

  const edit = (next: AiEndpoint[]) => {
    setError(undefined)
    setDraft(next)
  }

  /** Save the table at once. The error comes back to the caller, who shows it where the person is looking. */
  const commit = async (next: AiEndpoint[]): Promise<{ answer?: SavedEndpoints; error?: AdminApiError }> => {
    setBusy(true)
    try {
      const answer = await api.saveEndpoints(next)
      apply(answer)
      return { answer }
    } catch (caught) {
      return { error: asError(caught) }
    } finally {
      setBusy(false)
    }
  }

  const warnOf = (answer: SavedEndpoints): string | undefined =>
    answer.bundles_losing_rows.length > 0 ? t('admin.models.bundlesLosing', { bundles: answer.bundles_losing_rows.map((lost) => `${lost.bundle} (${lost.missing.join(', ')})`).join('・') }) : undefined

  /**
   * Save `next` (a whole table): what still names a row it takes out is asked about first. After it is saved, the
   * draft loses the rows that went too, so a removal made while other edits wait keeps those edits.
   */
  const save = async (next: AiEndpoint[], message: string, confirmed = false): Promise<AdminApiError | 'held' | undefined> => {
    const removed = removedRows(saved, next)
    if (removed.length > 0 && !confirmed) {
      const keyLost = losesKey(removed, next)
      let references: RemovalReference[] = []
      let lookupFailed = false
      try {
        const [bundlesNow, tokens] = await Promise.all([api.bundles(), api.tokens()])
        references = referencesOf(removed, bundlesNow.bundles, tokens.tokens)
      } catch {
        lookupFailed = true
      }
      if (references.length > 0 || lookupFailed || keyLost) {
        setReview({ next, removed, references, lookupFailed, keyLost, message })
        return 'held'
      }
    }
    const before = saved
    const { answer, error: failed } = await commit(next)
    if (failed || !answer) return failed
    const gone = new Set(removed.flatMap((row) => (row.id ? [row.id] : [])))
    setDraft((previous) => {
      if (previous === undefined) return undefined
      const left = previous.filter((row) => !row.id || !gone.has(row.id))
      return isChanged(left, next) ? left : undefined
    })
    const canUndo = removed.length === 0 || undoable(removed, next)
    const warn = warnOf(answer)
    say(warn ? `${message} ${warn}` : message, canUndo ? { label: t('admin.models.undo'), run: () => void undo(before) } : undefined, warn ? 'warn' : undefined)
    setReview(undefined)
    return undefined
  }

  const undo = async (before: AiEndpoint[]) => {
    const { error: failed } = await commit(before)
    if (failed) setError(failed)
    else say(t('admin.models.undone'))
  }

  const saveDraft = async () => {
    if (!draft) return
    setError(undefined)
    const result = await save(draft, t('admin.models.saved'))
    if (result instanceof AdminApiError) setError(result)
  }

  /** Remove rows at once (from the saved table; a draft keeps its other edits). */
  const removeRows = async (gone: readonly AiEndpoint[]) => {
    setError(undefined)
    const ids = new Set(gone.flatMap((row) => (row.id ? [row.id] : [])))
    const unsaved = gone.filter((row) => !row.id || !saved.some((one) => one.id === row.id))
    if (unsaved.length === gone.length) {
      // Only rows of the draft: nothing saved to take out.
      setDraft(rows.filter((row) => !gone.includes(row)))
      return
    }
    const next = saved.filter((row) => !row.id || !ids.has(row.id))
    const name = gone.length === 1 ? (gone[0].label || gone[0].model || kindLabel(gone[0].service)) : t('admin.models.manyModels', { count: gone.length })
    if (unsaved.length > 0) setDraft(rows.filter((row) => !unsaved.includes(row)))
    const result = await save(next, t('admin.models.removed', { name }))
    if (result instanceof AdminApiError) setError(result)
  }

  const saveBundles = async (next: Bundle[], message: string, previous: Bundle[] | undefined): Promise<AdminApiError | undefined> => {
    const body = (list: Bundle[]) => list.map((bundle) => ({ id: bundle.id, ...(bundle.label ? { label: bundle.label } : {}), members: bundle.members }))
    try {
      await api.saveBundles(body(next))
      reload()
      say(message, previous ? { label: t('admin.models.undo'), run: () => void (api.saveBundles(body(previous)).then(() => { reload(); say(t('admin.models.undone')) }, (caught: unknown) => setError(asError(caught)))) } : undefined)
      return undefined
    } catch (caught) {
      return asError(caught)
    }
  }

  /**
   * Give a saved row another name in the API (`POST /admin/endpoints/rename`): its own write, after the draft is
   * saved; the pick follows the row (readable-row-ids-2026-11-24.md). Undone by the name given back.
   */
  const renamed = (answer: EndpointsAnswer, from: string, to: string, follow: (id: string) => void) => {
    apply(answer)
    // The draft's row takes the new id too: saved with the old one, it would be taken out and put in again.
    setDraft((previous) => (previous === undefined ? undefined : renameInRows(previous, from, to)))
    follow(to)
  }
  const rename = async (from: string, to: string, follow: (id: string) => void): Promise<AdminApiError | undefined> => {
    setBusy(true)
    try {
      renamed(await api.renameEndpoint(from, to), from, to, follow)
      say(t('admin.models.renamed', { from, to }), {
        label: t('admin.models.undo'),
        run: () => void api.renameEndpoint(to, from).then((answer) => { renamed(answer, to, from, follow); say(t('admin.models.undone')) }, (caught: unknown) => setError(asError(caught))),
      })
      return undefined
    } catch (caught) {
      return asError(caught)
    } finally {
      setBusy(false)
    }
  }
  /** Turn a group, a row or a bundle off for a time, or on again: its own write, at once, with the undo. */
  const switchOff = async (kind: DisabledKind, name: string, label: string, off: boolean) => {
    setBusy(true)
    setError(undefined)
    try {
      applyDisabled(await api.setDisabled(kind, name, off))
      say(t(off ? 'admin.off.turnedOff' : 'admin.off.turnedOn', { name: label }), {
        label: t('admin.models.undo'),
        run: () => void api.setDisabled(kind, name, !off).then((answer) => { applyDisabled(answer); say(t('admin.models.undone')) }, (caught: unknown) => setError(asError(caught))),
      })
    } catch (caught) {
      setError(asError(caught))
    } finally {
      setBusy(false)
    }
  }
  const offs = offState.data
  const offOf = (kind: DisabledKind, name: string, label: string, inherited = false): OffProps | undefined => {
    if (!offs) return undefined
    const list = kind === 'group' ? offs.groups : kind === 'row' ? offs.rows : offs.bundles
    return { off: list.includes(name), inherited, busy, onToggle: (off) => void switchOff(kind, name, label, off) }
  }
  /** A saved row's switch; a row only in the draft has none (the router does not know its id yet). */
  const rowOffOf = (row: AiEndpoint, label: string): OffProps | undefined =>
    row.id && saved.some((one) => one.id === row.id) ? offOf('row', row.id, label, offs?.groups.includes(row.group.trim()) ?? false) : undefined

  const renameOf = (id: string | undefined, follow: (id: string) => void): RenameProps | undefined =>
    id && saved.some((one) => one.id === id)
      ? { bundled: bundleList?.some((bundle) => bundle.members.includes(id)) ?? false, unsaved: dirty, onRename: (to) => rename(id, to, follow) }
      : undefined

  const pane = () => {
    if (current?.kind === 'bundle' && pickedBundle && bundleList) {
      return (
        <BundlePane key={pickedBundle.id} bundle={pickedBundle} bundles={bundleList} rows={saved} save={saveBundles}
          off={offOf('bundle', pickedBundle.id, pickedBundle.label || pickedBundle.id)}
          onSaved={(id) => {
            // A bundle saved under a new name is a new bundle to the router, which drops the old name's switch: an off
            // bundle stays off under its new name.
            if (id !== pickedBundle.id && offs?.bundles.includes(pickedBundle.id)) {
              void api.setDisabled('bundle', id, true).then(applyDisabled, (caught: unknown) => setError(asError(caught)))
            }
            setSelection({ kind: 'bundle', id })
          }}
          onRemoved={() => setSelection({ kind: 'bundles' })} />
      )
    }
    if (current?.kind === 'bundles') {
      return bundleList
        ? <BundlesSection bundles={bundleList} rows={saved} save={saveBundles} onOpen={(id) => setSelection({ kind: 'bundle', id })} />
        : bundles.error ? <ErrorNote error={bundles.error} /> : <p className="ui-loading-note">{t('admin.common.loading')}</p>
    }
    if (!place) return <p className={styles.placeholder}>{t('admin.tree.select')}</p>
    if (place.model && place.server) {
      const index = place.model.index
      const row = rows[index]
      const status = row.id ? statuses.get(row.id) : undefined
      return (
        <ModelPane
          key={row.id}
          row={row}
          status={status}
          disabled={busy}
          unloadWay={row.service === 'ollama' || row.service === 'strata' || (row.service === 'openai' && row.router_mode === true)}
          unloadReady={canUnloadRow(row, saved)}
          failure={row.id ? failures.get(row.id) : undefined}
          failuresKnown={activity.data !== undefined && activity.data !== null}
          now={activity.at ?? 0}
          onPatch={(patch, drop = []) => edit(rows.map((one, i) => {
            if (i !== index) return one
            const merged: AiEndpoint = { ...one, ...patch }
            for (const field of drop) delete merged[field]
            return merged
          }))}
          rename={renameOf(row.id, (id) => setSelection({ kind: 'model', id }))}
          off={rowOffOf(row, modelName(row) || row.id || '')}
          onUnload={() => setUnloading(row)}
          onRemove={() => void removeRows([row])}
          onSelectServer={() => place.group && place.server && setSelection({ kind: 'server', group: place.group.name, server: place.server.server.key })}
          api={api}
          checkReady={canCheckRow(row, saved)}
          onAutoSet={(patch, drop) => {
            const id = row.id
            setError(undefined)
            setDraft((previous) => (previous ?? saved).map((one) => {
              if (one.id !== id) return one
              const merged: AiEndpoint = { ...one, ...patch }
              for (const field of drop) delete merged[field]
              return merged
            }))
          }}
        />
      )
    }
    if (place.server && place.group) {
      const { server } = place.server
      const groupName = place.group.name
      return (
        <ServerPane
          key={place.server.node}
          api={api}
          server={server}
          rows={rows}
          saved={saved}
          taken={taken}
          statuses={statuses}
          disabled={busy}
          keyNeeded={needKey.has(server.key)}
          groups={groups}
          describeGroup={describeGroup}
          onRows={(next) => {
            edit(next)
            // A GPU group changed here moves the server in the tree: follow it.
            const moved = next.find((row) => row.id === server.key)
            if (moved && moved.group.trim() !== groupName) setSelection({ kind: 'server', group: moved.group.trim(), server: server.key })
          }}
          rename={server.llm ? undefined : renameOf(rows[server.indices[0]].id, (id) => setSelection({ kind: 'server', group: groupName, server: id }))}
          off={server.llm ? undefined : rowOffOf(rows[server.indices[0]], serverLabel(rows[server.indices[0]], kindLabel(server.service)))}
          onRemove={() => void removeRows(server.indices.map((index) => rows[index]))}
          onSelectModel={(id) => setSelection({ kind: 'model', id })}
        />
      )
    }
    if (place.group) {
      const group = place.group
      return (
        <GroupPane
          key={group.name}
          group={group}
          others={tree.map((one) => one.name).filter((name) => name !== group.name)}
          disabled={busy}
          off={group.name ? offOf('group', group.name, group.name) : undefined}
          onRename={(to) => {
            edit(renameGroup(rows, group.name, to))
            setSelection({ kind: 'group', group: to })
          }}
          onAdd={() => setAdding({ group: group.name })}
          onSelectServer={(key) => setSelection({ kind: 'server', group: group.name, server: key })}
        />
      )
    }
    return null
  }

  const loadError = endpoints.error
  return (
    <section className={styles.screen} aria-labelledby="models-title">
      <div className={styles.head}>
        <h2 id="models-title" className={styles.titleBar}>{t('admin.models.title')}</h2>
        <div className={styles.actions}>
          <button type="button" className="ui-icon-button" aria-label={t('admin.common.refresh')} title={t('admin.common.refresh')} onClick={reload}>
            <RefreshCw size={16} aria-hidden="true" />
          </button>
          <button type="button" className="ui-primary-action" disabled={busy} onClick={() => setAdding({})}>
            <Plus size={16} aria-hidden="true" /> {t('admin.models.add')}
          </button>
        </div>
      </div>

      {loadError && <ErrorNote error={loadError} />}
      {!endpoints.data && !loadError && <p className="ui-loading-note">{t('admin.common.loading')}</p>}

      {endpoints.data && (
        <div className={styles.frame}>
          <div className={styles.layout}>
            <aside className={`panel ${styles.side}`}>
              <ModelTree tree={tree} bundles={bundleTree} off={offs ?? undefined} selection={current} onSelect={setSelection} />
            </aside>
            <div className={`panel ${styles.main}`}>
              {pane()}
            </div>
          </div>
        </div>
      )}

      {(dirty || error) && (
        <div className={styles.saveBar} role="region" aria-label={t('admin.tree.save.region')}>
          {error ? <ErrorNote error={error} /> : <span className={styles.saveText}>{needKey.size > 0 ? t('admin.servers.keyNeededBar') : t('admin.tree.save.changed')}</span>}
          <div className={styles.saveActions}>
            {dirty && (
              <button type="button" className="ui-secondary-action" disabled={busy} onClick={() => { setDraft(undefined); setError(undefined) }}>
                <Undo2 size={16} aria-hidden="true" /> {t('admin.tree.save.discard')}
              </button>
            )}
            {dirty && (
              <button type="button" className="ui-primary-action" disabled={busy || needKey.size > 0} aria-busy={busy} onClick={() => void saveDraft()}>
                <Save size={16} aria-hidden="true" /> {t('admin.tree.save.save')}
              </button>
            )}
            {!dirty && error && <button type="button" className="ui-secondary-action" onClick={() => setError(undefined)}>{t('admin.common.close')}</button>}
          </div>
        </div>
      )}

      {adding && (
        <AddModelWizard
          api={api}
          initialKind={adding.kind}
          initialGroup={adding.group}
          rows={rows}
          taken={taken}
          onClose={() => setAdding(undefined)}
          onAdd={async (added) => {
            const before = saved
            const { answer, error: failed } = await commit([...saved, ...added])
            if (failed || !answer) return failed
            setDraft((previous) => (previous === undefined ? undefined : [...previous, ...added]))
            const first = added[0]
            if (first?.id) setSelection({ kind: 'server', group: first.group.trim(), server: first.id })
            say(t('admin.models.added', { count: added.length }), { label: t('admin.models.undo'), run: () => void undo(before) })
            setAdding(undefined)
            return undefined
          }}
        />
      )}

      {review && (
        <RemovalDialog
          removed={review.removed.length}
          references={review.references}
          lookupFailed={review.lookupFailed}
          keyLost={review.keyLost}
          onCancel={() => setReview(undefined)}
          onSave={() => {
            const held = review
            setReview(undefined)
            void (async () => {
              const result = await save(held.next, held.message, true)
              if (result instanceof AdminApiError) setError(result)
            })()
          }}
        />
      )}

      {unloading?.id && (
        <UnloadDialog api={api} rowId={unloading.id} name={modelName(unloading) || rowName(unloading, kindLabel(unloading.service))} onClose={() => { setUnloading(undefined); reload() }} />
      )}

      <Toast toast={toast} onClose={closeToast} />
    </section>
  )
}

export default ModelsScreen
