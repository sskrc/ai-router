import { useCallback, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Layers, Plus, RotateCcw, Save, Trash2 } from 'lucide-react'
import SelectMenu from '../../components/SelectMenu'
import type { SelectMenuOption } from '../../components/SelectMenu'
import RowField from '../../components/RowField'
import { rowName } from '../endpoints/editor/endpointRows'
import { randomUUID } from '../../utils/randomId'
import { AdminApiError } from '../../api/client'
import type { BundlesAnswer, EndpointsAnswer } from '../../api/types'
import ErrorNote from '../../components/ErrorNote'
import { useLoad } from '../../components/useLoad'
import { useSession } from '../../SessionContext'
import { useReportUnsaved } from '../../UnsavedContext'
import { bundleRows, bundlesOf, draftsOf, isChanged, problemsOf } from './bundleDraft'
import type { BundleDraft } from './bundleDraft'
import styles from './BundlesScreen.module.css'

/**
 * The model sets (the router's bundles): backends the admin declares to serve the same model, shown to a
 * caller under one name. A request names the set, and the router picks the backend that is up and has room
 * (section 6). The backends come from the table of the backends screen; one Save replaces the list. The page keeps
 * this screen mounted (hidden) when another is shown, so edits not saved survive the move; `visit` counts the times it was
 * entered, and each time the backends are read again (they may have changed).
 */
const BundlesScreen: React.FC<{ visit: number }> = ({ visit }) => {
  const { t } = useTranslation()
  const { api } = useSession()
  const bundlesLoaded = useLoad<BundlesAnswer>(useCallback((signal: AbortSignal) => api.bundles(signal), [api]))
  const tableLoaded = useLoad<EndpointsAnswer>(useCallback((signal: AbortSignal) => api.endpoints(signal), [api]), visit)
  const [loadedFrom, setLoadedFrom] = useState<BundlesAnswer>()
  const [saved, setSaved] = useState<BundlesAnswer['bundles']>([])
  const [drafts, setDrafts] = useState<BundleDraft[]>([])
  const [error, setError] = useState<AdminApiError>()
  const [done, setDone] = useState(false)
  const [busy, setBusy] = useState(false)
  if (bundlesLoaded.data && bundlesLoaded.data !== loadedFrom) {
    setLoadedFrom(bundlesLoaded.data)
    setSaved(bundlesLoaded.data.bundles)
    setDrafts(draftsOf(bundlesLoaded.data.bundles))
  }

  const tableRows = tableLoaded.data?.rows ?? []
  const rows = bundleRows(tableRows)
  const options: SelectMenuOption[] = rows.map((row) => ({
    value: row.id as string,
    label: rowName(row, t(`admin.kinds.services.${row.service}.label`, row.service)),
    meta: `${row.model} · ${row.group}`,
  }))
  const problems = problemsOf(drafts, rows)
  const changed = isChanged(drafts, saved)
  useReportUnsaved('bundles', changed)
  const patch = (key: string, change: Partial<BundleDraft>) => {
    setDone(false)
    setDrafts((previous) => previous.map((draft) => (draft.key === key ? { ...draft, ...change } : draft)))
  }

  const save = async () => {
    setBusy(true)
    setError(undefined)
    try {
      const answer = await api.saveBundles(bundlesOf(drafts))
      setSaved(answer.bundles)
      setDrafts(draftsOf(answer.bundles))
      setDone(true)
    } catch (caught) {
      setError(caught instanceof AdminApiError ? caught : new AdminApiError(0, 'unreachable'))
    } finally {
      setBusy(false)
    }
  }

  const loadError = bundlesLoaded.error ?? tableLoaded.error
  return (
    <section className={styles.screen} aria-labelledby="bundles-title">
      <div>
        <h2 id="bundles-title" className={styles.title}><Layers size={22} aria-hidden="true" /> {t('admin.bundles.title')}</h2>
        <p className={styles.lead}>{t('admin.bundles.lead')}</p>
      </div>

      {loadError && <ErrorNote error={loadError} />}
      {(!bundlesLoaded.data || !tableLoaded.data) && !loadError && <p className="ui-loading-note">{t('admin.common.loading')}</p>}

      {bundlesLoaded.data && tableLoaded.data && (
        <>
          {rows.length === 0 && <p className={styles.note}>{t('admin.bundles.noRows')}</p>}
          <ul className={styles.list}>
            {drafts.map((draft, index) => (
              <li key={draft.key} className={`panel ${styles.card}`}>
                <div className={styles.fields}>
                  <RowField label={t('admin.bundles.name')} htmlFor={`bundle-${index}-id`} hint={problems[draft.key] ? <span className={styles.problem} role="alert">{t(`admin.bundles.problems.${problems[draft.key]}`)}</span> : t('admin.bundles.nameHint')}>
                    <input id={`bundle-${index}-id`} type="text" className="ui-input" value={draft.id} maxLength={64} aria-invalid={problems[draft.key] ? true : undefined} onChange={(event) => patch(draft.key, { id: event.target.value })} />
                  </RowField>
                  <RowField label={t('admin.bundles.label')} htmlFor={`bundle-${index}-label`} hint={t('admin.bundles.labelHint')}>
                    <input id={`bundle-${index}-label`} type="text" className="ui-input" value={draft.label} onChange={(event) => patch(draft.key, { label: event.target.value })} />
                  </RowField>
                  <RowField wide label={t('admin.bundles.members')} htmlFor={`bundle-${index}-members`} hint={t('admin.bundles.membersHint')}>
                    <SelectMenu id={`bundle-${index}-members`} multiple value={draft.members} options={options} placeholder={t('admin.bundles.pick')} onChange={(members) => patch(draft.key, { members })} />
                  </RowField>
                </div>
                <button type="button" className="ui-icon-button ui-icon-button--danger" aria-label={t('admin.bundles.remove', { name: draft.id || t('admin.bundles.unnamed') })} title={t('admin.bundles.remove', { name: draft.id || t('admin.bundles.unnamed') })}
                  onClick={() => { setDone(false); setDrafts((previous) => previous.filter((one) => one.key !== draft.key)) }}>
                  <Trash2 size={16} aria-hidden="true" />
                </button>
              </li>
            ))}
            {drafts.length === 0 && <li className={styles.note}>{t('admin.bundles.empty')}</li>}
          </ul>
          <div>
            <button type="button" className="ui-outline-action" disabled={busy} onClick={() => { setDone(false); setDrafts((previous) => [...previous, { key: randomUUID(), id: '', label: '', members: [] }]) }}>
              <Plus size={16} aria-hidden="true" /> {t('admin.bundles.add')}
            </button>
          </div>
        </>
      )}

      {error && <ErrorNote error={error} />}
      {done && !changed && <div className={styles.saved} role="status">{t('admin.bundles.saved')}</div>}

      <div className={styles.bar} role="group" aria-label={t('admin.bundles.saveBar')}>
        <span className={styles.barText} aria-live="polite">{changed ? t('admin.endpoints.changed') : t('admin.endpoints.unchanged')}</span>
        <button type="button" className="ui-secondary-action" disabled={!changed || busy} onClick={() => { setDrafts(draftsOf(saved)); setError(undefined) }}>
          <RotateCcw size={16} aria-hidden="true" /> {t('admin.endpoints.revert')}
        </button>
        <button type="button" className="ui-primary-action" disabled={!changed || busy || Object.keys(problems).length > 0} aria-busy={busy} onClick={() => void save()}>
          <Save size={16} aria-hidden="true" /> {t('admin.endpoints.save')}
        </button>
      </div>
    </section>
  )
}

export default BundlesScreen
