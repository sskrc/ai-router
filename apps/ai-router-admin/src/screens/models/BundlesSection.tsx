import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Layers, Pencil, Plus, Save, Trash2 } from 'lucide-react'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import { AdminApiError } from '../../api/client'
import type { Bundle } from '../../api/types'
import Dialog from '../../components/Dialog'
import ErrorNote from '../../components/ErrorNote'
import { randomUUID } from '../../utils/randomId'
import { draftsOf, listOf, problemOf } from '../bundles/bundleDraft'
import BundleFields from './BundleFields'
import type { BundleDraft } from '../bundles/bundleDraft'
import { rowName } from '../endpoints/editor/endpointRows'
import styles from './BundlesSection.module.css'

/** A new bundle, in a dialog: it has no node in the tree until it is saved. */
const BundleDialog: React.FC<{
  draft: BundleDraft
  others: readonly BundleDraft[]
  rows: readonly AiEndpoint[]
  onSave: (draft: BundleDraft) => Promise<AdminApiError | undefined>
  onClose: () => void
}> = ({ draft: start, others, rows, onSave, onClose }) => {
  const { t } = useTranslation()
  const [draft, setDraft] = useState(start)
  const [error, setError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)
  const problem = problemOf(draft, others, rows)
  const save = async () => {
    setBusy(true)
    setError(await onSave(draft))
    setBusy(false)
  }
  return (
    <Dialog wide busy={busy} title={t('admin.bundles.newTitle')} onClose={onClose}
      footer={(
        <>
          <button type="button" className="ui-secondary-action" disabled={busy} onClick={onClose}>{t('admin.common.cancel')}</button>
          <button type="button" className="ui-primary-action" disabled={busy || problem !== undefined} aria-busy={busy} onClick={() => void save()}>
            <Save size={16} aria-hidden="true" /> {t('admin.bundles.save')}
          </button>
        </>
      )}>
      <BundleFields draft={draft} others={others} rows={rows} onChange={setDraft} />
      {error && <ErrorNote error={error} />}
    </Dialog>
  )
}

/**
 * The bundles' pane (the tree's "bundles" node): one name for several models that run the same thing. A bundle is
 * changed on its own pane (its node in the tree, `onOpen`); a new one is made in a dialog and then opened. Adding,
 * changing or removing one saves the whole list at once (`save`), and the screen offers the undo.
 */
const BundlesSection: React.FC<{
  bundles: readonly Bundle[]
  rows: readonly AiEndpoint[]
  /** Saves the list; resolves to the error where the router refused it. */
  save: (next: Bundle[], message: string, undo: Bundle[] | undefined) => Promise<AdminApiError | undefined>
  /** Open a bundle's own pane. */
  onOpen: (id: string) => void
}> = ({ bundles, rows, save, onOpen }) => {
  const { t } = useTranslation()
  const [editing, setEditing] = useState<{ draft: BundleDraft }>()
  const [error, setError] = useState<AdminApiError>()
  const drafts = draftsOf(bundles)
  const nameOfRow = (id: string) => {
    const row = rows.find((one) => one.id === id)
    return row ? rowName(row, t(`admin.kinds.services.${row.service}.label`, row.service)) : id
  }

  return (
    <section className={styles.section} aria-labelledby="models-bundles">
      <header className={styles.head}>
        <h3 id="models-bundles" className={styles.title}><Layers size={16} aria-hidden="true" /> {t('admin.bundles.title')}</h3>
        <button type="button" className="ui-outline-action" onClick={() => setEditing({ draft: { key: randomUUID(), id: '', label: '', members: [] } })}>
          <Plus size={16} aria-hidden="true" /> {t('admin.bundles.add')}
        </button>
      </header>
      <p className={styles.lead}>{t('admin.bundles.lead')}</p>
      {error && <ErrorNote error={error} />}
      <ul className={`panel ${styles.list}`}>
        {drafts.map((draft) => (
          <li key={draft.key} className={styles.line}>
            <button type="button" className={styles.name} onClick={() => onOpen(draft.id)}>
              <span className="ui-text-ellipsis">{draft.label || draft.id}</span>
              <span className={`ui-text-ellipsis ${styles.sub}`}>{draft.members.map(nameOfRow).join('・')}</span>
            </button>
            <button type="button" className="ui-icon-button" aria-label={t('admin.bundles.edit', { name: draft.id })} title={t('admin.bundles.edit', { name: draft.id })} onClick={() => onOpen(draft.id)}>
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
          others={drafts}
          rows={rows}
          onClose={() => setEditing(undefined)}
          onSave={async (draft) => {
            const failed = await save(listOf([...drafts, draft]), t('admin.bundles.saved', { name: draft.id.trim() }), [...bundles])
            if (!failed) {
              setEditing(undefined)
              onOpen(draft.id.trim())
            }
            return failed
          }}
        />
      )}
    </section>
  )
}

export default BundlesSection
