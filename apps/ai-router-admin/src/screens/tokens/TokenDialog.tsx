import { useCallback, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { ChevronRight } from 'lucide-react'
import { AdminApiError } from '../../api/client'
import type { MadeToken, TokenRow } from '../../api/types'
import Dialog from '../../components/Dialog'
import ErrorNote from '../../components/ErrorNote'
import { isImeComposing } from '../../components/ime'
import { useLoad } from '../../components/useLoad'
import { useSession } from '../../SessionContext'
import { rowName } from '../endpoints/editor/endpointRows'
import choicesFor from './choices'
import PolicyFields from './PolicyFields'
import { PRESETS, draftOf, policyOf, presetPolicy } from './policyForm'
import type { FieldProblem, PolicyDraft, PolicyField, Preset } from './policyForm'
import styles from './TokenDialog.module.css'

/**
 * Makes a token or changes a live token's permissions. A new token starts from what it is for (an app, an indexer, an
 * admin): pick that, name it, and it is made; the fine settings are under "Settings in detail". Changing a live token
 * shows the settings. The router's answer to a policy it cannot use comes back as its reasons, under the form; nothing
 * changes then.
 */
const TokenDialog: React.FC<{
  token?: TokenRow
  onClose: () => void
  onMade: (made: MadeToken) => void
  onChanged: (token: TokenRow) => void
}> = ({ token, onClose, onMade, onChanged }) => {
  const { t } = useTranslation()
  const { api } = useSession()
  const [name, setName] = useState(token?.name ?? '')
  const [preset, setPreset] = useState<Preset>('app')
  const [draft, setDraft] = useState<PolicyDraft>(() => draftOf(token?.policy ?? presetPolicy('app')))
  const [detail, setDetail] = useState(token !== undefined)
  const [problems, setProblems] = useState<Partial<Record<PolicyField, FieldProblem>>>({})
  const [error, setError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)
  const endpoints = useLoad(useCallback((signal: AbortSignal) => api.endpoints(signal), [api]))
  const bundles = useLoad(useCallback((signal: AbortSignal) => api.bundles(signal), [api]))
  const choices = useMemo(
    () =>
      endpoints.data && bundles.data
        ? choicesFor(
            endpoints.data.rows.filter((row) => row.id).map((row) => ({ id: row.id as string, label: rowName(row, t(`admin.kinds.services.${row.service}.label`, row.service)), meta: `${t(`admin.kinds.services.${row.service}.label`, row.service)} · ${row.group}` })),
            bundles.data.bundles.map((bundle) => ({ id: bundle.id, label: bundle.label || bundle.id, meta: t('admin.policy.models.setMembers', { count: bundle.members.length }) })),
          )
        : undefined,
    [endpoints.data, bundles.data, t],
  )

  const pick = (next: Preset) => {
    setPreset(next)
    setDraft(draftOf(presetPolicy(next)))
  }

  const save = async () => {
    const result = policyOf(draft)
    if (!result.ok) {
      setProblems(result.problems)
      setDetail(true)
      setError(undefined)
      return
    }
    setProblems({})
    setError(undefined)
    setBusy(true)
    try {
      if (token) onChanged((await api.setTokenPolicy(token.id, result.policy)).token)
      else onMade(await api.createToken(name.trim(), result.policy))
    } catch (caught) {
      setError(caught instanceof AdminApiError ? caught : new AdminApiError(0, 'unreachable'))
      setBusy(false)
    }
  }

  return (
    <Dialog
      wide
      busy={busy}
      title={token ? t('admin.tokens.editTitle', { name: token.name }) : t('admin.tokens.newTitle')}
      onClose={onClose}
      footer={
        <>
          <button type="button" className="ui-secondary-action" disabled={busy} onClick={onClose}>{t('admin.common.cancel')}</button>
          <button type="button" className="ui-primary-action" disabled={busy || (!token && !name.trim())} aria-busy={busy} onClick={() => void save()}>
            {token ? t('admin.tokens.savePolicy') : t('admin.tokens.create')}
          </button>
        </>
      }
    >
      {!token && (
        <>
          <fieldset className={styles.presets}>
            <legend className="ui-field-label">{t('admin.tokens.presets.legend')}</legend>
            {PRESETS.map((one) => (
              <label key={one} className={`${styles.preset} ${preset === one ? styles.presetOn : ''}`}>
                <input type="radio" name="token-preset" checked={preset === one} onChange={() => pick(one)} />
                <span className={styles.presetText}>
                  <span className={styles.presetLabel}>{t(`admin.tokens.presets.${one}.label`)}</span>
                  <span className={styles.presetMeta}>{t(`admin.tokens.presets.${one}.meta`)}</span>
                </span>
              </label>
            ))}
          </fieldset>
          <div>
            <label className="ui-field-label" htmlFor="token-name">{t('admin.tokens.name')}</label>
            <input id="token-name" type="text" className="ui-input" value={name} maxLength={64} autoComplete="off" placeholder={t('admin.tokens.namePlaceholder')} onChange={(event) => setName(event.target.value)}
              onKeyDown={(event) => { if (event.key === 'Enter' && !isImeComposing(event) && name.trim() && !busy) { event.preventDefault(); void save() } }} />
            <div className="ui-field-hint">{t('admin.tokens.nameHint')}</div>
          </div>
          <button type="button" className={styles.more} aria-expanded={detail} onClick={() => setDetail((open) => !open)}>
            <ChevronRight size={16} aria-hidden="true" className={detail ? styles.moreOpen : undefined} /> {t('admin.tokens.detail')}
          </button>
        </>
      )}
      {detail && <PolicyFields draft={draft} onChange={setDraft} problems={problems} choices={choices} />}
      {Object.keys(problems).length > 0 && <p role="alert">{t('admin.policy.problems.summary')}</p>}
      {error && <ErrorNote error={error} />}
    </Dialog>
  )
}

export default TokenDialog
