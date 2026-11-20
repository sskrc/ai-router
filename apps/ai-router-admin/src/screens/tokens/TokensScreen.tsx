import { useCallback, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Ban, KeyRound, Pencil, Plus, RefreshCw, ShieldAlert } from 'lucide-react'
import { AdminApiError } from '../../api/client'
import type { MadeToken, TokenRow } from '../../api/types'
import Dialog from '../../components/Dialog'
import ErrorNote from '../../components/ErrorNote'
import { useLoad } from '../../components/useLoad'
import { useSession } from '../../SessionContext'
import SecretDialog from './SecretDialog'
import TokenDialog from './TokenDialog'
import { kindOfPolicy } from './policyForm'
import { whenText } from './tokenText'
import styles from './TokensScreen.module.css'

type Open = { kind: 'new' } | { kind: 'edit'; token: TokenRow } | { kind: 'revoke'; token: TokenRow } | { kind: 'secret'; made: MadeToken }

/**
 * The tokens: who may call the router and with what permissions. A token is made
 * here with its policy and shown once; its policy can be changed while it is
 * live, and it can be revoked at once. A revoked token stays in the list, with
 * when it was revoked.
 */
const TokensScreen: React.FC = () => {
  const { t, i18n } = useTranslation()
  const { api } = useSession()
  const [refresh, setRefresh] = useState(0)
  const { data, error } = useLoad(useCallback((signal: AbortSignal) => api.tokens(signal), [api]), refresh)
  const [open, setOpen] = useState<Open>()
  const [revokeError, setRevokeError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)

  const close = () => {
    setOpen(undefined)
    setRevokeError(undefined)
  }
  const reload = () => setRefresh((n) => n + 1)

  const revoke = async (token: TokenRow) => {
    setBusy(true)
    setRevokeError(undefined)
    try {
      await api.revokeToken(token.id)
      close()
      reload()
    } catch (caught) {
      setRevokeError(caught instanceof AdminApiError ? caught : new AdminApiError(0, 'unreachable'))
    } finally {
      setBusy(false)
    }
  }

  const tokens = data?.tokens ?? []
  return (
    <section className={styles.screen} aria-labelledby="tokens-title">
      <div className={styles.head}>
        <div>
          <h2 id="tokens-title" className={styles.title}><KeyRound size={22} aria-hidden="true" /> {t('admin.tokens.title')}</h2>
          <p className={styles.lead}>{t('admin.tokens.lead')}</p>
        </div>
        <div className={styles.actions}>
          <button type="button" className="ui-icon-button" aria-label={t('admin.common.refresh')} title={t('admin.common.refresh')} onClick={reload}>
            <RefreshCw size={16} aria-hidden="true" />
          </button>
          <button type="button" className="ui-primary-action" onClick={() => setOpen({ kind: 'new' })}>
            <Plus size={16} aria-hidden="true" /> {t('admin.tokens.new')}
          </button>
        </div>
      </div>

      {error && <ErrorNote error={error} />}
      {!data && !error && <p className="ui-loading-note">{t('admin.common.loading')}</p>}

      {data && (
        <ul className={`panel ${styles.list}`}>
          {tokens.map((token) => {
            const revoked = token.revoked_at !== null
            return (
              <li key={token.id} className={`${styles.row} ${revoked ? styles.revoked : ''}`}>
                <div className={styles.who}>
                  <span className={`ui-text-ellipsis ${styles.name}`}>{token.name}</span>
                  <span className={styles.meta}>
                    <code>{token.id}</code> · {t('admin.tokens.created', { when: whenText(token.created_at, i18n.language) })}
                  </span>
                </div>
                <div className={styles.what}>
                  <span className={`${styles.state} ${revoked ? styles.stateRevoked : styles.stateLive}`}>
                    {revoked ? t('admin.tokens.revokedAt', { when: whenText(token.revoked_at, i18n.language) }) : t('admin.tokens.live')}
                  </span>
                  <span className={styles.chip}>{t(`admin.tokens.kinds.${kindOfPolicy(token.policy)}`)}</span>
                  {token.policy.admin && (
                    <span className={`${styles.chip} ${styles.chipWarn}`}><ShieldAlert size={12} aria-hidden="true" /> {t('admin.tokens.adminChip')}</span>
                  )}
                  {token.policy.external_providers && <span className={`${styles.chip} ${styles.chipWarn}`}>{t('admin.tokens.externalChip')}</span>}
                  <span className={styles.chip}>{token.policy.models.includes('*') ? t('admin.tokens.modelsAll') : t('admin.tokens.modelsSome', { count: token.policy.models.length })}</span>
                  <span className={styles.chip}>{t('admin.tokens.classChip', { class: t(`admin.policy.classes.${token.policy.max_class}.label`) })}</span>
                  <span className={styles.lastUsed}>
                    {token.last_used_at === undefined ? t('admin.tokens.lastUsedUnknown') : token.last_used_at === null ? t('admin.tokens.neverUsed') : t('admin.tokens.lastUsed', { when: whenText(token.last_used_at, i18n.language) })}
                  </span>
                </div>
                {!revoked && (
                  <div className={styles.rowActions}>
                    <button type="button" className="ui-icon-button" aria-label={t('admin.tokens.edit', { name: token.name })} title={t('admin.tokens.edit', { name: token.name })} onClick={() => setOpen({ kind: 'edit', token })}>
                      <Pencil size={16} aria-hidden="true" />
                    </button>
                    <button type="button" className="ui-icon-button ui-icon-button--danger" aria-label={t('admin.tokens.revoke', { name: token.name })} title={t('admin.tokens.revoke', { name: token.name })} onClick={() => setOpen({ kind: 'revoke', token })}>
                      <Ban size={16} aria-hidden="true" />
                    </button>
                  </div>
                )}
              </li>
            )
          })}
          {tokens.length === 0 && <li className={styles.empty}>{t('admin.tokens.empty')}</li>}
        </ul>
      )}

      {open?.kind === 'new' && (
        <TokenDialog onClose={close} onChanged={close} onMade={(made) => { setOpen({ kind: 'secret', made }); reload() }} />
      )}
      {open?.kind === 'edit' && <TokenDialog token={open.token} onClose={close} onMade={close} onChanged={() => { close(); reload() }} />}
      {open?.kind === 'secret' && <SecretDialog name={open.made.token.name} secret={open.made.secret} onClose={close} />}
      {open?.kind === 'revoke' && (
        <Dialog
          role="alertdialog"
          busy={busy}
          title={t('admin.tokens.revokeTitle', { name: open.token.name })}
          onClose={close}
          footer={
            <>
              <button type="button" className="ui-secondary-action" disabled={busy} onClick={close}>{t('admin.common.cancel')}</button>
              <button type="button" className="ui-danger-solid" disabled={busy} aria-busy={busy} onClick={() => void revoke(open.token)}>{t('admin.tokens.revokeConfirm')}</button>
            </>
          }
        >
          <p className={styles.confirm}>{t('admin.tokens.revokeBody')}</p>
          {revokeError && <ErrorNote error={revokeError} />}
        </Dialog>
      )}
    </section>
  )
}

export default TokensScreen
