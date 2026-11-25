import { useTranslation } from 'react-i18next'
import { CircleCheck, LoaderCircle, RefreshCw, Sparkles, TriangleAlert } from 'lucide-react'
import type { AdminApiError } from '../../../api/client'
import type { Checked, ModelCheckPart } from '../../../api/types'
import type { AutoStatus } from '../../endpoints/editor/autoSettings'
import { checkErrorKey } from '../../endpoints/editor/serverModel'
import styles from './AutoPanel.module.css'

/** A trial running: which part, and where it is among the parts. */
export interface AutoRunning {
  part: ModelCheckPart
  step: number
  total: number
}

/** A part that failed in the latest press. */
export interface AutoFailure {
  part: ModelCheckPart
  error: AdminApiError
}

/** What each trial found, folded away: each way of telling the thinking on and off, each depth, the image's answer. */
const Details: React.FC<{ checked: Checked }> = ({ checked }) => {
  const { t } = useTranslation()
  const { thinking, effort, images, context } = checked
  return (
    <details className={styles.details}>
      <summary>{t('rowEditor.auto.details')}</summary>
      {thinking && (
        <>
          <p className={styles.line}>{t('rowEditor.auto.parts.thinking')}: {t(`rowEditor.thinking.${thinking.support}`)}{thinking.wire ? ` (${thinking.wire})` : ''}</p>
          {thinking.in_content && <p className={styles.warn}><TriangleAlert size={14} aria-hidden="true" /> {t('rowEditor.auto.thinking.inContent')}</p>}
          <div className={styles.tableBox}>
            <table className={styles.table}>
              <thead><tr><th scope="col">{t('rowEditor.auto.thinking.wire')}</th><th scope="col">{t('rowEditor.auto.thinking.on')}</th><th scope="col">{t('rowEditor.auto.thinking.off')}</th></tr></thead>
              <tbody>
                {thinking.tries.map((one) => (
                  <tr key={one.wire ?? 'one'} className={one.wire === thinking.wire ? styles.chosen : undefined} title={one.detail}>
                    <td className={styles.mono}>{one.wire ?? t('rowEditor.auto.thinking.oneWay')}</td>
                    <td>{t(`rowEditor.auto.thinking.reply.${one.on}`)}</td>
                    <td>{t(`rowEditor.auto.thinking.reply.${one.off}`)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}
      {effort && (
        <>
          <p className={styles.line}>
            {t('rowEditor.auto.parts.effort')}: {effort.levels.length ? effort.levels.join(', ') : t(effort.capped ? 'rowEditor.auto.effort.capped' : 'rowEditor.auto.effort.unchanged')}
            {effort.tries.some((one) => one.declared) && ` (${t('rowEditor.auto.effort.declared')})`}
          </p>
          <div className={styles.tableBox}>
            <table className={styles.table}>
              <thead><tr><th scope="col">{t('rowEditor.auto.effort.level')}</th><th scope="col">{t('rowEditor.auto.effort.taken')}</th><th scope="col">{t('rowEditor.auto.effort.amount')}</th></tr></thead>
              <tbody>
                {effort.tries.map((one) => (
                  <tr key={one.level} className={effort.levels.includes(one.level) ? styles.chosen : undefined} title={one.detail}>
                    <td className={styles.mono}>{one.level}{one.read_as ? ` → ${one.read_as}` : ''}</td>
                    <td>{t(one.taken ? 'rowEditor.auto.effort.yes' : 'rowEditor.auto.effort.no')}</td>
                    <td>{one.declared ? t('rowEditor.auto.effort.listed') : one.taken ? one.thinking.toLocaleString() : '-'}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}
      {images && <p className={styles.line}>{t('rowEditor.auto.parts.images')}: {t(images.supported ? 'rowEditor.images.on' : 'rowEditor.images.off')} ({t('rowEditor.auto.images.answer', { answer: images.answer })})</p>}
      {context && <p className={styles.line}>{t('rowEditor.auto.parts.context')}: {context.tokens.toLocaleString()}</p>}
    </details>
  )
}

/**
 * The model's one "auto" press (model-checks-2026-11-25.md): it tries the model part by part and sets the fields
 * from what it found. Green with when it was fetched while the fields hold that; "changed" once one is changed by
 * hand; it can always be pressed again.
 */
const AutoPanel: React.FC<{
  status: AutoStatus
  checked: Checked | null | undefined
  /** The row is saved as drawn: the router tries the saved row. */
  ready: boolean
  disabled: boolean
  running: AutoRunning | null
  failures: readonly AutoFailure[]
  onRun: () => void
}> = ({ status, checked, ready, disabled, running, failures, onRun }) => {
  const { t } = useTranslation()
  const fetched = status.state === 'fetched'
  const when = status.state === 'never' ? '' : new Date(status.at).toLocaleString()
  return (
    <section className={styles.panel} aria-label={t('rowEditor.auto.title')}>
      <div className={styles.bar}>
        <button type="button" className={`ui-outline-action ${fetched ? styles.fetched : ''}`} aria-pressed={fetched}
          disabled={disabled || !ready || running !== null} onClick={onRun}>
          {running ? <LoaderCircle size={14} className={styles.spin} aria-hidden="true" />
            : fetched ? <CircleCheck size={14} aria-hidden="true" />
              : status.state === 'changed' ? <RefreshCw size={14} aria-hidden="true" /> : <Sparkles size={14} aria-hidden="true" />}
          {' '}{t(fetched ? 'rowEditor.auto.fetched' : 'rowEditor.auto.button')}
        </button>
        <span className={fetched ? styles.stateGood : status.state === 'changed' ? styles.stateChanged : styles.state} role="status">
          {running
            ? t('rowEditor.auto.running', { part: t(`rowEditor.auto.parts.${running.part}`), step: running.step, total: running.total })
            : status.state === 'fetched' ? t('rowEditor.auto.fetchedAt', { when })
              : status.state === 'changed' ? t('rowEditor.auto.changed', { when }) : t('rowEditor.auto.never')}
        </span>
      </div>
      <p className={styles.hint}>{ready ? t('rowEditor.auto.lead') : t('rowEditor.auto.saveFirst')}</p>
      {failures.map((failure) => (
        <p key={failure.part} className={styles.warn} role="alert">
          <TriangleAlert size={14} aria-hidden="true" /> {t(`rowEditor.auto.parts.${failure.part}`)}: {t(checkErrorKey(failure.error))}
          {failure.error.detail && <code className={styles.detail}>{failure.error.detail}</code>}
        </p>
      ))}
      {checked && (checked.thinking || checked.effort || checked.images || checked.context) && <Details checked={checked} />}
    </section>
  )
}

export default AutoPanel
