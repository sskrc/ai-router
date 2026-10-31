import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { AdminApiError } from '../../api/client'
import type { MadeToken, TokenRow } from '../../api/types'
import Dialog from '../../components/Dialog'
import ErrorNote from '../../components/ErrorNote'
import { useSession } from '../../SessionContext'
import PolicyFields from './PolicyFields'
import { draftOf, emptyPolicy, policyOf } from './policyForm'
import type { FieldProblem, PolicyDraft, PolicyField } from './policyForm'

/**
 * Makes a token (a name and a policy) or changes a live token's policy. The
 * router's answer to a policy it cannot use comes back as its reasons, under
 * the form; nothing changes then.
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
  const [draft, setDraft] = useState<PolicyDraft>(() => draftOf(token?.policy ?? emptyPolicy()))
  const [problems, setProblems] = useState<Partial<Record<PolicyField, FieldProblem>>>({})
  const [error, setError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)

  const save = async () => {
    const result = policyOf(draft)
    if (!result.ok) {
      setProblems(result.problems)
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
        <div>
          <label className="ui-field-label" htmlFor="token-name">{t('admin.tokens.name')}</label>
          <input id="token-name" type="text" className="glass-input" value={name} maxLength={64} autoComplete="off" placeholder={t('admin.tokens.namePlaceholder')} onChange={(event) => setName(event.target.value)} />
          <div className="ui-field-hint">{t('admin.tokens.nameHint')}</div>
        </div>
      )}
      <PolicyFields draft={draft} onChange={setDraft} problems={problems} />
      {Object.keys(problems).length > 0 && <p role="alert">{t('admin.policy.problems.summary')}</p>}
      {error && <ErrorNote error={error} />}
    </Dialog>
  )
}

export default TokenDialog
