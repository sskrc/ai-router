import { useCallback, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Ban, KeyRound, Pause, Pencil, Play, Plus, RefreshCw, ShieldAlert } from 'lucide-react'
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
 * The tokens: who may call the router and with what permissions, as one table
 * (admin-tables-tokens-benchmark-2026-11-22.md B1): a token a line, a column a
 * permission. A token is made here with its policy and shown once; its policy
 * can be changed while it is live, and it can be revoked at once. A revoked
 * token stays in the table, faded, with when it was revoked as its title. A live
 * token can be turned off for a time and on again, with the same secret
 * (disable-switches-2026-11-25.md).
 */
const TokensScreen: React.FC = () => {
  const { t, i18n } = useTranslation()
  const { api } = useSession()
  const [refresh, setRefresh] = useState(0)
  const { data, error } = useLoad(useCallback((signal: AbortSignal) => api.tokens(signal), [api]), refresh)
  const [open, setOpen] = useState<Open>()
  const [revokeError, setRevokeError] = useState<AdminApiError>()
  const [switchError, setSwitchError] = useState<AdminApiError>()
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

  const setDisabled = async (token: TokenRow, disabled: boolean) => {
    setBusy(true)
    setSwitchError(undefined)
    try {
      await api.setTokenDisabled(token.id, disabled)
      reload()
    } catch (caught) {
      setSwitchError(caught instanceof AdminApiError ? caught : new AdminApiError(0, 'unreachable'))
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
      {switchError && <ErrorNote error={switchError} />}
      {!data && !error && <p className="ui-loading-note">{t('admin.common.loading')}</p>}

      {data && (
        <div className={`panel ${styles.tableWrap}`} tabIndex={0} role="region" aria-label={t('admin.tokens.title')}>
          <table className={styles.table}>
            <thead>
              <tr>
                <th scope="col">{t('admin.tokens.columns.name')}</th>
                <th scope="col">{t('admin.tokens.columns.kind')}</th>
                <th scope="col">{t('admin.tokens.columns.state')}</th>
                <th scope="col">{t('admin.tokens.columns.models')}</th>
                <th scope="col">{t('admin.tokens.columns.maxClass')}</th>
                <th scope="col">{t('admin.tokens.columns.external')}</th>
                <th scope="col">{t('admin.tokens.columns.admin')}</th>
                <th scope="col">{t('admin.tokens.columns.lastUsed')}</th>
                <th scope="col">{t('admin.tokens.columns.created')}</th>
                <th scope="col"><span className={styles.srOnly}>{t('admin.tokens.columns.actions')}</span></th>
              </tr>
            </thead>
            <tbody>
              {tokens.map((token) => {
                const revoked = token.revoked_at !== null
                // A router without the switch leaves the field out: no button.
                const switchable = token.disabled_at !== undefined
                const off = !revoked && token.disabled_at != null
                const yesNo = (on: boolean) => (on ? t('admin.tokens.cell.yes') : <span className={styles.quiet}>{t('admin.tokens.cell.no')}</span>)
                return (
                  <tr key={token.id} className={revoked || off ? styles.revoked : undefined}>
                    <th scope="row" className={styles.who}>
                      <span className={styles.name}>{token.name}</span>
                      <code className={styles.id}>{token.id}</code>
                    </th>
                    <td>{t(`admin.tokens.kinds.${kindOfPolicy(token.policy)}`)}</td>
                    <td>
                      {revoked
                        ? <span className={styles.quiet} title={whenText(token.revoked_at, i18n.language)}>{t('admin.tokens.cell.revoked')}</span>
                        : off
                          ? <span className={styles.warn} title={t('admin.tokens.disabledSince', { when: whenText(token.disabled_at ?? null, i18n.language) })}>{t('admin.tokens.cell.disabled')}</span>
                          : <span className={styles.live}>{t('admin.tokens.live')}</span>}
                    </td>
                    <td>{token.policy.models.includes('*') ? t('admin.tokens.cell.all') : t('admin.tokens.cell.count', { count: token.policy.models.length })}</td>
                    <td><code>{token.policy.max_class}</code></td>
                    <td>{yesNo(token.policy.external_providers)}</td>
                    <td>{token.policy.admin ? <span className={styles.warn}><ShieldAlert size={13} aria-hidden="true" /> {t('admin.tokens.cell.yes')}</span> : yesNo(false)}</td>
                    <td className={styles.when}>
                      {token.last_used_at === undefined
                        ? <span className={styles.quiet}>{t('admin.tokens.cell.unknown')}</span>
                        : token.last_used_at === null
                          ? <span className={styles.quiet}>{t('admin.tokens.neverUsed')}</span>
                          : whenText(token.last_used_at, i18n.language)}
                    </td>
                    <td className={styles.when}>{whenText(token.created_at, i18n.language)}</td>
                    <td className={styles.rowActions}>
                      {!revoked && (
                        <>
                          <button type="button" className="ui-icon-button" aria-label={t('admin.tokens.edit', { name: token.name })} title={t('admin.tokens.edit', { name: token.name })} onClick={() => setOpen({ kind: 'edit', token })}>
                            <Pencil size={16} aria-hidden="true" />
                          </button>
                          {switchable && (
                            <button type="button" className="ui-icon-button" disabled={busy}
                              aria-label={t(off ? 'admin.tokens.enable' : 'admin.tokens.disable', { name: token.name })}
                              title={t(off ? 'admin.tokens.enable' : 'admin.tokens.disable', { name: token.name })}
                              onClick={() => void setDisabled(token, !off)}>
                              {off ? <Play size={16} aria-hidden="true" /> : <Pause size={16} aria-hidden="true" />}
                            </button>
                          )}
                          <button type="button" className="ui-icon-button ui-icon-button--danger" aria-label={t('admin.tokens.revoke', { name: token.name })} title={t('admin.tokens.revoke', { name: token.name })} onClick={() => setOpen({ kind: 'revoke', token })}>
                            <Ban size={16} aria-hidden="true" />
                          </button>
                        </>
                      )}
                    </td>
                  </tr>
                )
              })}
              {tokens.length === 0 && (
                <tr><td colSpan={10} className={styles.empty}>{t('admin.tokens.empty')}</td></tr>
              )}
            </tbody>
          </table>
        </div>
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
