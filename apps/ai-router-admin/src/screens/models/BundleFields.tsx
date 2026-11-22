import { useTranslation } from 'react-i18next'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import RowField from '../../components/RowField'
import SelectMenu from '../../components/SelectMenu'
import type { SelectMenuOption } from '../../components/SelectMenu'
import { bundleRows, problemOf } from '../bundles/bundleDraft'
import type { BundleDraft } from '../bundles/bundleDraft'
import { rowName } from '../endpoints/editor/endpointRows'
import styles from './BundlesSection.module.css'

/** A bundle's fields: its name, its label, the models it sends to. The add dialog and the bundle's pane draw them. */
const BundleFields: React.FC<{
  draft: BundleDraft
  others: readonly BundleDraft[]
  rows: readonly AiEndpoint[]
  disabled?: boolean
  /** The fields alone, laid out by the block they sit in (a pane's `RowBlock`), not in a column of their own. */
  bare?: boolean
  onChange: (draft: BundleDraft) => void
}> = ({ draft, others, rows, disabled = false, bare = false, onChange }) => {
  const { t } = useTranslation()
  const candidates = bundleRows(rows)
  const options: SelectMenuOption[] = candidates.map((row) => ({ value: row.id as string, label: rowName(row, t(`admin.kinds.services.${row.service}.label`, row.service)), meta: `${row.model} · ${row.group}` }))
  const problem = problemOf(draft, others, rows)
  const fields = (
    <>
      {candidates.length === 0 && <p className={styles.note}>{t('admin.bundles.noRows')}</p>}
      <RowField label={t('admin.bundles.name')} htmlFor="bundle-id" hint={problem && draft.id.trim() ? <span className={styles.problem} role="alert">{t(`admin.bundles.problems.${problem}`)}</span> : t('admin.bundles.nameHint')}>
        <input id="bundle-id" type="text" className="ui-input" value={draft.id} maxLength={64} disabled={disabled} aria-invalid={problem && draft.id.trim() ? true : undefined} onChange={(event) => onChange({ ...draft, id: event.target.value })} />
      </RowField>
      <RowField label={t('admin.bundles.label')} htmlFor="bundle-label" hint={t('admin.bundles.labelHint')}>
        <input id="bundle-label" type="text" className="ui-input" value={draft.label} disabled={disabled} onChange={(event) => onChange({ ...draft, label: event.target.value })} />
      </RowField>
      <RowField wide label={t('admin.bundles.members')} htmlFor="bundle-members" hint={t('admin.bundles.membersHint')}>
        <SelectMenu id="bundle-members" multiple value={draft.members} options={options} placeholder={t('admin.bundles.pick')} disabled={disabled} onChange={(members) => onChange({ ...draft, members })} />
      </RowField>
    </>
  )
  return bare ? fields : <div className={styles.fields}>{fields}</div>
}

export default BundleFields
