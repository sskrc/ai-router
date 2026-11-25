import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Boxes, Save, Trash2, Undo2 } from 'lucide-react'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import type { AdminApiError } from '../../../api/client'
import type { Bundle } from '../../../api/types'
import ErrorNote from '../../../components/ErrorNote'
import RowBlock from '../../endpoints/editor/RowBlock'
import { draftsOf, listOf, problemOf } from '../../bundles/bundleDraft'
import type { BundleDraft } from '../../bundles/bundleDraft'
import BundleFields from '../BundleFields'
import { OffBadge, OffButton } from './OffSwitch'
import type { OffProps } from './OffSwitch'
import styles from './Pane.module.css'

/**
 * One bundle (a node under the tree's bundles, admin-tree-bundles-2026-11-22.md): its name, label and the models it
 * sends to, changed in place and saved by its own button (bundles are saved apart from the table, at once, with the
 * undo), and removed. A rename keeps the bundle picked under its new name (`onSaved`).
 */
const BundlePane: React.FC<{
  bundle: Bundle
  bundles: readonly Bundle[]
  rows: readonly AiEndpoint[]
  save: (next: Bundle[], message: string, undo: Bundle[] | undefined) => Promise<AdminApiError | undefined>
  /** The bundle was saved under `id` (its name may be new). */
  onSaved: (id: string) => void
  onRemoved: () => void
  /** Turning the bundle off for a time; `undefined` where the router has no switch. */
  off?: OffProps
}> = ({ bundle, bundles, rows, save, onSaved, onRemoved, off }) => {
  const { t } = useTranslation()
  const drafts = draftsOf(bundles)
  const start = drafts.find((one) => one.key === bundle.id) as BundleDraft
  const others = drafts.filter((one) => one.key !== bundle.id)
  const [draft, setDraft] = useState<BundleDraft>(start)
  const [error, setError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)
  const changed = JSON.stringify(listOf([draft])) !== JSON.stringify(listOf([start]))
  const problem = problemOf(draft, others, rows)

  const run = async (next: Bundle[], message: string, after: () => void) => {
    setBusy(true)
    const failed = await save(next, message, [...bundles])
    setBusy(false)
    setError(failed)
    if (!failed) after()
  }

  return (
    <section className={styles.pane} aria-labelledby="pane-title">
      <div className={styles.head}>
        <span className={styles.icon}><Boxes size={20} aria-hidden="true" /></span>
        <div className={styles.titles}>
          <p className={styles.level}>{t('admin.tree.bundle.level')}</p>
          <h3 id="pane-title" className={styles.title}>{bundle.label || bundle.id}</h3>
          <div className={styles.facts}>
            <span className={styles.mono}>{bundle.id}</span>
            <span>{t('admin.tree.bundle.summary', { count: bundle.members.length })}</span>
            <OffBadge off={off} />
          </div>
        </div>
        <div className={styles.actions}>
          <OffButton off={off} disabled={busy} />
          <button type="button" className="ui-outline-action" disabled={busy}
            onClick={() => void run(listOf(others), t('admin.bundles.removed', { name: bundle.id }), onRemoved)}>
            <Trash2 size={14} aria-hidden="true" /> {t('admin.tree.bundle.remove')}
          </button>
        </div>
      </div>

      {off && <p className={styles.note}>{t('admin.off.bundleNote')}</p>}

      <RowBlock title={t('admin.tree.bundle.settings')}>
        <BundleFields bare draft={draft} others={others} rows={rows} disabled={busy} onChange={(next) => { setError(undefined); setDraft(next) }} />
      </RowBlock>
      <div className={styles.paneActions}>
        <button type="button" className="ui-secondary-action" disabled={busy || !changed} onClick={() => { setError(undefined); setDraft(start) }}>
          <Undo2 size={16} aria-hidden="true" /> {t('admin.tree.save.discard')}
        </button>
        <button type="button" className="ui-primary-action" disabled={busy || !changed || problem !== undefined} aria-busy={busy}
          onClick={() => void run(listOf(drafts.map((one) => (one.key === bundle.id ? draft : one))), t('admin.bundles.saved', { name: draft.id.trim() }), () => onSaved(draft.id.trim()))}>
          <Save size={16} aria-hidden="true" /> {t('admin.bundles.save')}
        </button>
      </div>
      {error && <ErrorNote error={error} />}
    </section>
  )
}

export default BundlePane
