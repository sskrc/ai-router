import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { PowerOff, Trash2 } from 'lucide-react'
import { AdminApiError } from '../../../api/client'
import type { AdminApi } from '../../../api/client'
import type { ActivityEntry, Checked, RowStatus } from '../../../api/types'
import { KindMark } from '../../../kinds/KindMark'
import { spanText } from '../../../utils/format'
import { ModelFields, ThinkingFields } from '../../endpoints/editor/LlmFields'
import { ParallelField } from '../../endpoints/editor/OperationFields'
import RowBlock from '../../endpoints/editor/RowBlock'
import { State } from '../../endpoints/editor/StateDot'
import { hostOf } from '../../endpoints/editor/endpointRows'
import { SERVICE_KINDS, hasField, kindOf } from '../../endpoints/editor/kinds'
import type { BackendRow } from '../../endpoints/editor/kinds'
import { modelName } from '../../endpoints/editor/serverModel'
import { autoParts, autoPatch, autoStatus, autoTargets } from '../../endpoints/editor/autoSettings'
import type { AutoField } from '../../endpoints/editor/autoSettings'
import AutoPanel from './AutoPanel'
import type { AutoFailure, AutoRunning } from './AutoPanel'
import ApiNameField from './ApiNameField'
import { OffBadge, OffButton } from './OffSwitch'
import type { OffProps } from './OffSwitch'
import type { RenameProps } from './ApiNameField'
import styles from './Pane.module.css'

/**
 * One model of a chat server (the third level of the models tree, admin-tree-2026-11-22.md): its state, unload,
 * its latest failure, its one "auto" press (model-checks-2026-11-25.md: the model is tried part by part and the
 * fields its trials decide are set from what was found) and its own fields (id, name, context, temperature,
 * thinking, parallel). A field left empty shows what the fetch found, else what the server said of it in the last
 * round (model-facts-from-backend-2026-11-22.md). What the server shares (address, key, GPU group, router mode) is
 * on the server's pane.
 */
const ModelPane: React.FC<{
  row: BackendRow
  status: RowStatus | undefined
  disabled: boolean
  /** The kind can let a model go (Ollama, Strata, a llama-server in router mode): the button is drawn. */
  unloadWay: boolean
  /** The router holds the row as drawn, so it can be asked: the button works. */
  unloadReady: boolean
  /** The latest failed call; `undefined` with `failuresKnown` is none. */
  failure: ActivityEntry | undefined
  failuresKnown: boolean
  now: number
  onPatch: (patch: Partial<BackendRow>, drop?: (keyof BackendRow)[]) => void
  /** The row is saved: its name in the API can be changed. */
  rename?: RenameProps
  /** The row is saved and the router has the switch: it can be turned off for a time. */
  off?: OffProps
  onUnload: () => void
  onRemove: () => void
  onSelectServer: () => void
  /** The way to try the model; without it, no "auto" press is drawn. */
  api?: AdminApi
  /** The row is saved as drawn (`canCheckRow`): the router can try it. */
  checkReady?: boolean
  /**
   * Write what the fetch found to the row (`patch`) and empty `drop`: the table as it is when the trials end, not
   * as it was when the press began (they take minutes).
   */
  onAutoSet?: (patch: Partial<BackendRow>, drop: AutoField[]) => void
}> = ({ row, status, disabled, unloadWay, unloadReady, failure, failuresKnown, now, onPatch, rename, off, onUnload, onRemove, onSelectServer, api, checkReady = false, onAutoSet }) => {
  const { t } = useTranslation()
  const rowId = row.id
  const kind = kindOf(SERVICE_KINDS, row.service)
  // What the latest trial kept: every part found so far, which stands over the table read before it.
  const [kept, setKept] = useState<Checked | null | undefined>(undefined)
  const [running, setRunning] = useState<AutoRunning | null>(null)
  const [failures, setFailures] = useState<AutoFailure[]>([])
  const checked = kept ?? status?.checked
  const busy = disabled || running !== null

  /** Try each part in turn (the depths only for a model found to think, on a way that carries one), then set the fields. */
  const runAuto = async () => {
    if (!api || !rowId) return
    const parts = autoParts(kind).filter((part) => !(part === 'context' && row.service === 'ollama'))
    const failed: AutoFailure[] = []
    let latest = checked
    setFailures([])
    for (const [index, part] of parts.entries()) {
      if (part === 'effort' && (latest?.thinking?.support === 'none' || latest?.thinking?.wire === 'chat_template_kwargs')) continue
      setRunning({ part, step: index + 1, total: parts.length })
      try {
        const answer = await api.checkModel(rowId, part)
        latest = answer.checked
        setKept(answer.checked)
      } catch (caught) {
        failed.push({ part, error: caught instanceof AdminApiError ? caught : new AdminApiError(0, 'unreachable') })
      }
    }
    setRunning(null)
    setFailures(failed)
    const { patch, drop } = autoPatch(autoTargets(row, kind, latest, status?.server))
    onAutoSet?.(patch, drop)
  }

  const name = modelName(row) || t('admin.servers.model.noName')
  const props = { row, kind, disabled: busy, idPrefix: `model-${row.id ?? 'new'}`, onPatch, server: status?.server, checked }
  const showLoaded = status?.loaded !== undefined && status.loaded !== null && (Boolean(kind?.can_unload) || row.router_mode === true)
  const kindLabel = t(`admin.kinds.services.${row.service}.label`, row.service)

  return (
    <section className={styles.pane} aria-labelledby="pane-title">
      <div className={styles.head}>
        <span className={styles.icon}><KindMark service={row.service} size={20} /></span>
        <div className={styles.titles}>
          <p className={styles.level}>{t('admin.tree.model.level')}</p>
          <h3 id="pane-title" className={styles.title}>{name}</h3>
          <div className={styles.facts}>
            <button type="button" className={styles.linkButton} onClick={onSelectServer}>
              <span className={styles.mono}>{kindLabel} · {hostOf(row.url) || '-'}</span>
            </button>
            {status?.liveness === 'down' && <State tone="bad">{t('rowEditor.status.liveness.down')}</State>}
            {status?.busy === true && <State tone="good">{t('admin.servers.model.inUse')}</State>}
            {showLoaded && <State tone={status?.loaded ? 'good' : 'quiet'}>{t(status?.loaded ? 'rowEditor.status.loaded' : 'rowEditor.status.unloaded')}</State>}
            {!status && <span>{t('admin.servers.model.unsaved')}</span>}
            <OffBadge off={off} />
          </div>
        </div>
        <div className={styles.actions}>
          <OffButton off={off} disabled={disabled} />
          {unloadWay && (
            <button type="button" className="ui-outline-action" disabled={disabled || !unloadReady}
              title={unloadReady ? t('admin.servers.unload.button') : t('admin.servers.unload.needsSave')}
              aria-label={t('admin.servers.unload.of', { model: name })} onClick={onUnload}>
              <PowerOff size={14} aria-hidden="true" /> {t('admin.servers.unload.button')}
            </button>
          )}
          <button type="button" className="ui-outline-action" disabled={disabled} onClick={onRemove}>
            <Trash2 size={14} aria-hidden="true" /> {t('admin.tree.model.remove')}
          </button>
        </div>
      </div>

      {(off?.off || off?.inherited) && <p className={styles.note}>{t('admin.off.rowNote')}</p>}

      <p className={styles.note}>
        {t('admin.tree.model.lastFailure')}:{' '}
        {!failuresKnown && <span>{t('admin.models.failureUnknown')}</span>}
        {failuresKnown && !failure && <span>{t('admin.models.failureNone')}</span>}
        {failure && <span className={styles.failed}>{t('admin.models.failureAt', { span: spanText((now - failure.at) / 1000), code: failure.error?.code ?? String(failure.status) })}</span>}
      </p>

      {api && autoParts(kind).length > 0 && (
        <AutoPanel status={autoStatus(row, kind, checked, status?.server)} checked={checked} ready={checkReady && rowId !== undefined} disabled={disabled}
          running={running} failures={failures} onRun={() => void runAuto()} />
      )}

      {rename && row.id && <ApiNameField key={row.id} id={row.id} idPrefix={props.idPrefix} disabled={disabled} {...rename} />}
      {hasField(kind, 'model') && (
        <RowBlock title={t('rowEditor.blocks.model')}>
          <ModelFields {...props} />
        </RowBlock>
      )}
      {hasField(kind, 'thinking') && (
        <RowBlock title={t('rowEditor.blocks.thinking')}>
          <ThinkingFields {...props} />
        </RowBlock>
      )}
      {hasField(kind, 'max_parallel') && (
        <RowBlock title={t('rowEditor.blocks.operation')}>
          <ParallelField {...props} />
        </RowBlock>
      )}
    </section>
  )
}

export default ModelPane
