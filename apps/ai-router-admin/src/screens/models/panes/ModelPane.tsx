import { useCallback } from 'react'
import { useTranslation } from 'react-i18next'
import { PowerOff, Trash2 } from 'lucide-react'
import type { AdminApi } from '../../../api/client'
import type { ActivityEntry, ModelFactsAnswer, ModelFactsRequest, RowStatus } from '../../../api/types'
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
import { askKey, useAsk } from '../../endpoints/editor/useDiscover'
import ApiNameField from './ApiNameField'
import { OffBadge, OffButton } from './OffSwitch'
import type { OffProps } from './OffSwitch'
import type { RenameProps } from './ApiNameField'
import styles from './Pane.module.css'

/**
 * One model of a chat server (the third level of the models tree, admin-tree-2026-11-22.md): its state, unload,
 * its latest failure and its own fields (id, name, context, temperature, thinking, parallel). A field left empty
 * shows what the server said of the model in the last round (model-facts-from-backend-2026-11-22.md), or, once the
 * admin has asked it on a press, what it said then (model-thinking-fetch-2026-11-25.md). What the server shares
 * (address, key, GPU group, router mode) is on the server's pane.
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
  /** The way to ask the server of the model now; without it, no press is drawn. */
  api?: AdminApi
  /** The question for the row as it stands (`factsRequestFor`); none where it cannot be asked yet. */
  factsRequest?: ModelFactsRequest
}> = ({ row, status, disabled, unloadWay, unloadReady, failure, failuresKnown, now, onPatch, rename, off, onUnload, onRemove, onSelectServer, api, factsRequest }) => {
  const { t } = useTranslation()
  const asked = useAsk(useCallback((request: ModelFactsRequest) => (api ? api.modelFacts(request) : Promise.reject(new Error('no api'))), [api]))
  // An answer stands for the server, key and model it was asked of: once one of them changes, it is not shown.
  const factsState = asked.state.phase !== 'idle' && factsRequest && asked.state.for === askKey(factsRequest) ? asked.state : { phase: 'idle' as const }
  const fetched: ModelFactsAnswer | undefined = factsState.phase === 'done' ? factsState.answer : undefined
  const fetch = api ? { ready: factsRequest !== undefined, state: factsState, run: () => { if (factsRequest) asked.run(factsRequest) } } : undefined
  const kind = kindOf(SERVICE_KINDS, row.service)
  const name = modelName(row) || t('admin.servers.model.noName')
  const props = { row, kind, disabled, idPrefix: `model-${row.id ?? 'new'}`, onPatch, server: fetched ?? status?.server }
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

      {rename && row.id && <ApiNameField key={row.id} id={row.id} idPrefix={props.idPrefix} disabled={disabled} {...rename} />}
      {hasField(kind, 'model') && (
        <RowBlock title={t('rowEditor.blocks.model')}>
          <ModelFields {...props} />
        </RowBlock>
      )}
      {hasField(kind, 'thinking') && (
        <RowBlock title={t('rowEditor.blocks.thinking')}>
          <ThinkingFields {...props} fetch={fetch} />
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
