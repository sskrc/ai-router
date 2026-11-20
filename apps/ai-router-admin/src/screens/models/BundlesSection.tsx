import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Layers, Pencil, Plus, Save, Trash2 } from 'lucide-react'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import { AdminApiError } from '../../api/client'
import type { Bundle } from '../../api/types'
import Dialog from '../../components/Dialog'
import ErrorNote from '../../components/ErrorNote'
import RowField from '../../components/RowField'
import SelectMenu from '../../components/SelectMenu'
import type { SelectMenuOption } from '../../components/SelectMenu'
import { randomUUID } from '../../utils/randomId'
import { bundleRows, bundlesOf, draftsOf, problemsOf } from '../bundles/bundleDraft'
import type { BundleDraft } from '../bundles/bundleDraft'
import { rowName } from '../endpoints/editor/endpointRows'
import styles from './BundlesSection.module.css'

const BundleDialog: React.FC<{
  draft: BundleDraft
  fresh: boolean
  others: readonly BundleDraft[]
  rows: readonly AiEndpoint[]
  onSave: (draft: BundleDraft) => Promise<AdminApiError | undefined>
  onClose: () => void
}> = ({ draft: start, fresh, others, rows, onSave, onClose }) => {
  const { t } = useTranslation()
  const [draft, setDraft] = useState(start)
  const [error, setError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)
  const candidates = bundleRows(rows)
  const options: SelectMenuOption[] = candidates.map((row) => ({ value: row.id as string, label: rowName(row, t(`admin.kinds.services.${row.service}.label`, row.service)), meta: `${row.model} · ${row.group}` }))
  const problem = problemsOf([...others, draft], candidates)[draft.key]
  const save = async () => {
    setBusy(true)
    setError(await onSave(draft))
    setBusy(false)
  }
  return (
    <Dialog wide busy={busy} title={t(fresh ? 'admin.bundles.newTitle' : 'admin.bundles.editTitle', { name: start.id })} onClose={onClose}
      footer={(
        <>
          <button type="button" className="ui-secondary-action" disabled={busy} onClick={onClose}>{t('admin.common.cancel')}</button>
          <button type="button" className="ui-primary-action" disabled={busy || problem !== undefined} aria-busy={busy} onClick={() => void save()}>
            <Save size={16} aria-hidden="true" /> {t('admin.bundles.save')}
          </button>
        </>
      )}>
      <div className={styles.fields}>
        {candidates.length === 0 && <p className={styles.note}>{t('admin.bundles.noRows')}</p>}
        <RowField label={t('admin.bundles.name')} htmlFor="bundle-id" hint={problem && draft.id.trim() ? <span className={styles.problem} role="alert">{t(`admin.bundles.problems.${problem}`)}</span> : t('admin.bundles.nameHint')}>
          <input id="bundle-id" type="text" className="ui-input" value={draft.id} maxLength={64} aria-invalid={problem && draft.id.trim() ? true : undefined} onChange={(event) => setDraft({ ...draft, id: event.target.value })} />
        </RowField>
        <RowField label={t('admin.bundles.label')} htmlFor="bundle-label" hint={t('admin.bundles.labelHint')}>
          <input id="bundle-label" type="text" className="ui-input" value={draft.label} onChange={(event) => setDraft({ ...draft, label: event.target.value })} />
        </RowField>
        <RowField wide label={t('admin.bundles.members')} htmlFor="bundle-members" hint={t('admin.bundles.membersHint')}>
          <SelectMenu id="bundle-members" multiple value={draft.members} options={options} placeholder={t('admin.bundles.pick')} onChange={(members) => setDraft({ ...draft, members })} />
        </RowField>
        {error && <ErrorNote error={error} />}
      </div>
    </Dialog>
  )
}

/**
 * The model sets, as lines among the models: one name for several models that run the same thing. Adding, changing or
 * removing one saves the whole list at once (`save`), and the screen offers the undo.
 */
const BundlesSection: React.FC<{
  bundles: readonly Bundle[]
  rows: readonly AiEndpoint[]
  /** Saves the list; resolves to the error where the router refused it. */
  save: (next: Bundle[], message: string, undo: Bundle[] | undefined) => Promise<AdminApiError | undefined>
}> = ({ bundles, rows, save }) => {
  const { t } = useTranslation()
  const [editing, setEditing] = useState<{ draft: BundleDraft; fresh: boolean }>()
  const [error, setError] = useState<AdminApiError>()
  const drafts = draftsOf(bundles)
  const nameOfRow = (id: string) => {
    const row = rows.find((one) => one.id === id)
    return row ? rowName(row, t(`admin.kinds.services.${row.service}.label`, row.service)) : id
  }
  const listOf = (next: readonly BundleDraft[]): Bundle[] => bundlesOf(next).map((bundle) => ({ id: bundle.id, label: bundle.label ?? null, members: bundle.members }))

  return (
    <section className={styles.section} aria-labelledby="models-bundles">
      <header className={styles.head}>
        <h3 id="models-bundles" className={styles.title}><Layers size={16} aria-hidden="true" /> {t('admin.bundles.title')}</h3>
        <button type="button" className="ui-outline-action" onClick={() => setEditing({ draft: { key: randomUUID(), id: '', label: '', members: [] }, fresh: true })}>
          <Plus size={16} aria-hidden="true" /> {t('admin.bundles.add')}
        </button>
      </header>
      <p className={styles.lead}>{t('admin.bundles.lead')}</p>
      {error && <ErrorNote error={error} />}
      <ul className={`panel ${styles.list}`}>
        {drafts.map((draft) => (
          <li key={draft.key} className={styles.line}>
            <div className={styles.name}>
              <span className="ui-text-ellipsis">{draft.label || draft.id}</span>
              <span className={`ui-text-ellipsis ${styles.sub}`}>{draft.members.map(nameOfRow).join('・')}</span>
            </div>
            <button type="button" className="ui-icon-button" aria-label={t('admin.bundles.edit', { name: draft.id })} title={t('admin.bundles.edit', { name: draft.id })} onClick={() => setEditing({ draft, fresh: false })}>
              <Pencil size={16} aria-hidden="true" />
            </button>
            <button type="button" className="ui-icon-button ui-icon-button--danger" aria-label={t('admin.bundles.remove', { name: draft.id })} title={t('admin.bundles.remove', { name: draft.id })}
              onClick={async () => setError(await save(listOf(drafts.filter((one) => one.key !== draft.key)), t('admin.bundles.removed', { name: draft.id }), [...bundles]))}>
              <Trash2 size={16} aria-hidden="true" />
            </button>
          </li>
        ))}
        {drafts.length === 0 && <li className={styles.empty}>{t('admin.bundles.empty')}</li>}
      </ul>
      {editing && (
        <BundleDialog
          draft={editing.draft}
          fresh={editing.fresh}
          others={drafts.filter((one) => one.key !== editing.draft.key)}
          rows={rows}
          onClose={() => setEditing(undefined)}
          onSave={async (draft) => {
            const next = editing.fresh ? [...drafts, draft] : drafts.map((one) => (one.key === draft.key ? draft : one))
            const failed = await save(listOf(next), t('admin.bundles.saved', { name: draft.id.trim() }), [...bundles])
            if (!failed) setEditing(undefined)
            return failed
          }}
        />
      )}
    </section>
  )
}

export default BundlesSection
