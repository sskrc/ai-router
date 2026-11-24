import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { PenLine } from 'lucide-react'
import type { AdminApiError } from '../../../api/client'
import ErrorNote from '../../../components/ErrorNote'
import { isImeComposing } from '../../../components/ime'
import RowField from '../../../components/RowField'
import RowBlock from '../../endpoints/editor/RowBlock'
import { MAX_ID_CHARS, isUsableId } from '../../endpoints/editor/serverModel'
import styles from './Pane.module.css'

/**
 * A saved row's id, which is its name in the API (`GET /v1/models`, a request's `model`), and the way to change it
 * (readable-row-ids-2026-11-24.md). The change is its own write (`POST /admin/endpoints/rename`), not part of the
 * draft: the router moves the bundles and the policies that name the row with it, and the key stays. It waits for
 * the draft to be saved, so the table it renames is the one on the screen.
 */
export interface RenameProps {
  /** The row is in a bundle: the API calls it by the bundle's name. */
  bundled: boolean
  /** The draft has changes that are not saved. */
  unsaved: boolean
  onRename: (to: string) => Promise<AdminApiError | undefined>
}

const ApiNameField: React.FC<RenameProps & { id: string; idPrefix: string; disabled: boolean }> = ({ id, idPrefix, bundled, disabled, unsaved, onRename }) => {
  const { t } = useTranslation()
  const [typed, setTyped] = useState(id)
  const [error, setError] = useState<AdminApiError>()
  const to = typed.trim()
  const usable = isUsableId(to)
  const field = `${idPrefix}-api-name`

  const rename = async () => {
    setError(undefined)
    const failed = await onRename(to)
    if (failed) setError(failed)
  }

  return (
    <RowBlock title={t('admin.apiName.title')}>
      <RowField wide label={t('admin.apiName.label')} htmlFor={field}
        hint={unsaved ? t('admin.apiName.saveFirst') : to && !usable ? t('admin.apiName.invalid') : t(bundled ? 'admin.apiName.hintBundled' : 'admin.apiName.hint')}>
        <div className={styles.rename}>
          <input id={field} type="text" className={`ui-input ${styles.mono}`} value={typed} maxLength={MAX_ID_CHARS} spellCheck={false} autoComplete="off"
            disabled={disabled} aria-invalid={to !== '' && !usable}
            onChange={(event) => { setTyped(event.target.value); setError(undefined) }}
            onKeyDown={(event) => { if (event.key === 'Enter' && !isImeComposing(event) && usable && to !== id && !unsaved && !disabled) void rename() }} />
          <button type="button" className="ui-secondary-action" disabled={disabled || unsaved || !usable || to === id} onClick={() => void rename()}>
            <PenLine size={14} aria-hidden="true" /> {t('admin.apiName.rename')}
          </button>
        </div>
      </RowField>
      {error && <ErrorNote error={error} />}
    </RowBlock>
  )
}

export default ApiNameField
