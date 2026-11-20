import { useCallback, useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Plus, RefreshCw, Trash2 } from 'lucide-react'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import { AdminApiError } from '../../api/client'
import type { ActivityEntry, Bundle, SavedEndpoints } from '../../api/types'
import ErrorNote from '../../components/ErrorNote'
import ProblemNote from '../../components/ProblemNote'
import Toast from '../../components/Toast'
import type { ToastMessage } from '../../components/Toast'
import { CATEGORY_ICONS } from '../../kinds/catalog'
import { KindMark } from '../../kinds/KindMark'
import { addKindOf, hrefOf } from '../../hashTab'
import { useSession } from '../../SessionContext'
import { spanText } from '../../utils/format'
import RemovalDialog from '../endpoints/editor/RemovalDialog'
import { SERVICE_KINDS, kindOf } from '../endpoints/editor/kinds'
import { referencesOf, removedRows } from '../endpoints/editor/serverModel'
import type { RemovalReference } from '../endpoints/editor/serverModel'
import AddModelWizard from './AddModelWizard'
import BundlesSection from './BundlesSection'
import ModelDetailDialog from './ModelDetailDialog'
import { blocksOf, lastFailures, losesKey, undoable } from './modelsView'
import type { ModelLine, ModelState } from './modelsView'
import { useModelsData } from './useModelsData'
import styles from './ModelsScreen.module.css'

const STATE_TONES: Record<ModelState, string> = { loaded: styles.toneGood, standby: styles.toneQuiet, down: styles.toneBad, unknown: styles.toneQuiet }

/** A removal held for the person's word: models that something still names, or a key that cannot come back. */
interface Review {
  next: AiEndpoint[]
  removed: AiEndpoint[]
  references: RemovalReference[]
  lookupFailed: boolean
  keyLost: boolean
}

const asError = (caught: unknown): AdminApiError => (caught instanceof AdminApiError ? caught : new AdminApiError(0, 'unreachable'))

const Line: React.FC<{ line: ModelLine; failure: ActivityEntry | undefined; activityKnown: boolean; now: number; onOpen: () => void; onRemove: () => void }> = ({ line, failure, activityKnown, now, onOpen, onRemove }) => {
  const { t } = useTranslation()
  return (
    <li className={styles.line}>
      <button type="button" className={styles.open} onClick={onOpen} aria-label={t('admin.models.open', { name: line.name })}>
        <span className={styles.icon}><KindMark service={line.service} size={18} /></span>
        <span className={styles.name}>
          <span className={`ui-text-ellipsis ${styles.title}`}>{line.name}</span>
          <span className={`ui-text-ellipsis ${styles.sub}`}>{t('admin.models.where', { server: line.server, gpu: line.group })}</span>
        </span>
        <span className={`${styles.chip} ${STATE_TONES[line.state]}`}>{t(`admin.models.state.${line.state}`)}</span>
        <span className={styles.failure}>
          {!activityKnown && <span className={styles.sub}>{t('admin.models.failureUnknown')}</span>}
          {activityKnown && !failure && <span className={styles.sub}>{t('admin.models.failureNone')}</span>}
          {failure && <span className={styles.failed}>{t('admin.models.failureAt', { span: spanText((now - failure.at) / 1000), code: failure.error?.code ?? String(failure.status) })}</span>}
        </span>
      </button>
      <button type="button" className="ui-icon-button ui-icon-button--danger" aria-label={t('admin.models.remove', { name: line.name })} title={t('admin.models.remove', { name: line.name })} onClick={onRemove}>
        <Trash2 size={16} aria-hidden="true" />
      </button>
      {line.problem && (
        <div className={styles.problem}>
          <ProblemNote problem={line.problem} host={line.host} kind={t(`admin.kinds.services.${line.service}.label`, line.service)} model={line.name} />
        </div>
      )}
    </li>
  )
}

/**
 * The models: what a caller can ask for by name, filed by what it is for, each with where it runs, its state and its latest
 * failure. Everything is saved the moment it is done (a model added, a server's details, a removal): there is no save
 * bar, and a removal can be taken back from the toast. A model is added in three steps (the address, the models, the GPU);
 * a model's details are the editor of its server. The model sets are lines of the same screen.
 */
const ModelsScreen: React.FC = () => {
  const { t } = useTranslation()
  const { api } = useSession()
  const { endpoints, bundles, activity, apply, reload } = useModelsData(api)
  // `#/models/add/<kind>` (the docs' "add this kind") opens the wizard with the kind set; the address goes back to the screen's own.
  const [adding, setAdding] = useState<{ kind?: string } | undefined>(() => {
    const kind = addKindOf(window.location.hash)
    return kind !== undefined && kindOf(SERVICE_KINDS, kind) ? { kind } : undefined
  })
  useEffect(() => {
    if (addKindOf(window.location.hash) !== undefined) window.history.replaceState(null, '', hrefOf('models'))
  }, [])
  const [detail, setDetail] = useState<string>()
  const [review, setReview] = useState<Review>()
  const [toast, setToast] = useState<ToastMessage>()
  const [error, setError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)

  const rows = useMemo(() => endpoints.data?.rows ?? [], [endpoints.data])
  const statuses = useMemo(() => endpoints.data?.status ?? [], [endpoints.data])
  const kindLabel = (service: string) => t(`admin.kinds.services.${service}.label`, service)
  const blocks = blocksOf(rows, statuses, kindLabel)
  const failures = lastFailures(activity.data?.entries ?? [])
  const now = activity.at ?? 0
  const say = useCallback((text: string, action?: ToastMessage['action'], tone?: ToastMessage['tone']) => setToast({ id: Date.now(), text, action, tone }), [])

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

  /** Save `next`, a table that may take models out: what still names them is asked about first; the toast offers the undo. */
  const save = async (next: AiEndpoint[], message: string, confirmed = false): Promise<AdminApiError | 'held' | undefined> => {
    const removed = removedRows(rows, next)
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
        setReview({ next, removed, references, lookupFailed, keyLost })
        return 'held'
      }
    }
    const before = rows
    const { answer, error: failed } = await commit(next)
    if (failed || !answer) return failed
    const canUndo = removed.length === 0 || undoable(removed)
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

  const removeRows = async (gone: AiEndpoint[]) => {
    setError(undefined)
    const ids = new Set(gone.map((row) => row.id))
    const next = rows.filter((row) => !ids.has(row.id))
    const name = gone.length === 1 ? (gone[0].label || gone[0].model || kindLabel(gone[0].service)) : t('admin.models.manyModels', { count: gone.length })
    const result = await save(next, t('admin.models.removed', { name }))
    if (result instanceof AdminApiError) setError(result)
    else if (result === undefined) setDetail(undefined)
  }

  const saveBundles = async (next: Bundle[], message: string, previous: Bundle[] | undefined): Promise<AdminApiError | undefined> => {
    try {
      await api.saveBundles(next.map((bundle) => ({ id: bundle.id, ...(bundle.label ? { label: bundle.label } : {}), members: bundle.members })))
      reload()
      say(message, previous ? { label: t('admin.models.undo'), run: () => void (api.saveBundles(previous.map((bundle) => ({ id: bundle.id, ...(bundle.label ? { label: bundle.label } : {}), members: bundle.members }))).then(() => { reload(); say(t('admin.models.undone')) }, (caught: unknown) => setError(asError(caught)))) } : undefined)
      return undefined
    } catch (caught) {
      return asError(caught)
    }
  }

  const loadError = endpoints.error
  return (
    <section className={styles.screen} aria-labelledby="models-title">
      <div className={styles.head}>
        <div>
          <h2 id="models-title" className={styles.titleBar}>{t('admin.models.title')}</h2>
          <p className={styles.lead}>{t('admin.models.lead')}</p>
        </div>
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
      {error && <ErrorNote error={error} />}
      {!endpoints.data && !loadError && <p className="ui-loading-note">{t('admin.common.loading')}</p>}

      {endpoints.data && (
        <>
          {blocks.length === 0 && (
            <div className={`panel ${styles.empty}`}>
              <p>{t('admin.models.empty')}</p>
              <button type="button" className="ui-primary-action" onClick={() => setAdding({})}><Plus size={16} aria-hidden="true" /> {t('admin.models.add')}</button>
            </div>
          )}
          {blocks.map((block) => {
            const Icon = CATEGORY_ICONS[block.category]
            return (
              <section key={block.category} className={styles.block} aria-labelledby={`models-cat-${block.category}`}>
                <h3 id={`models-cat-${block.category}`} className={styles.blockTitle}>
                  <Icon size={16} aria-hidden="true" /> {t(`admin.kinds.categories.${block.category}.label`)}
                  <span className={styles.count}>{block.lines.length}</span>
                </h3>
                <ul className={`panel ${styles.list}`}>
                  {block.lines.map((line) => (
                    <Line key={line.id} line={line} failure={failures.get(line.id)} activityKnown={activity.data !== undefined && activity.data !== null} now={now}
                      onOpen={() => setDetail(line.id)} onRemove={() => void removeRows(rows.filter((row) => row.id === line.id))} />
                  ))}
                </ul>
              </section>
            )
          })}
          {bundles.data && <BundlesSection bundles={bundles.data.bundles} rows={rows} save={saveBundles} />}
        </>
      )}

      {adding && (
        <AddModelWizard
          api={api}
          initialKind={adding.kind}
          rows={rows}
          onClose={() => setAdding(undefined)}
          onAdd={async (added) => {
            const { answer, error: failed } = await commit([...rows, ...added])
            if (failed || !answer) return failed
            const before = rows
            say(t('admin.models.added', { count: added.length }), { label: t('admin.models.undo'), run: () => void undo(before) })
            setAdding(undefined)
            return undefined
          }}
        />
      )}

      {detail && (
        <ModelDetailDialog
          api={api}
          saved={rows}
          rowId={detail}
          statuses={statuses}
          onClose={() => setDetail(undefined)}
          onSave={async (next) => {
            const result = await save(next, t('admin.models.saved'))
            if (result === undefined) setDetail(undefined)
            return result instanceof AdminApiError ? result : undefined
          }}
          onRemoveServer={(gone) => void removeRows(gone)}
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
              const result = await save(held.next, t('admin.models.removed', { name: t('admin.models.manyModels', { count: held.removed.length }) }), true)
              if (result instanceof AdminApiError) setError(result)
              else setDetail(undefined)
            })()
          }}
        />
      )}

      <Toast toast={toast} onClose={() => setToast(undefined)} />
    </section>
  )
}

export default ModelsScreen
