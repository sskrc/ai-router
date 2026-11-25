import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Info, Trash2, Undo2 } from 'lucide-react'
import type { AdminApi } from '../../../api/client'
import type { RowStatus } from '../../../api/types'
import ProblemNote from '../../../components/ProblemNote'
import { problemOfStatus } from '../../../components/problem'
import { KindMark, PlaceTag } from '../../../kinds/KindMark'
import { KindPickerDialog } from '../../../kinds/KindPicker'
import { placeOf } from '../../../kinds/catalog'
import { latencyText } from '../../../utils/format'
import DocLink from '../../docs/DocLink'
import ConnectionFields from '../../endpoints/editor/ConnectionFields'
import LimitFields from '../../endpoints/editor/LimitFields'
import { ModelFields } from '../../endpoints/editor/LlmFields'
import OperationFields, { RouterModeField } from '../../endpoints/editor/OperationFields'
import RowBlock from '../../endpoints/editor/RowBlock'
import ServerModels from '../../endpoints/editor/ServerModels'
import { State } from '../../endpoints/editor/StateDot'
import { hostOf } from '../../endpoints/editor/endpointRows'
import type { ServiceChangeNotice } from '../../endpoints/editor/endpointRows'
import { SERVICE_KINDS, hasField, hasLimitFields, kindOf } from '../../endpoints/editor/kinds'
import type { BackendRow } from '../../endpoints/editor/kinds'
import { changeServerKind, isMixed, modelName, patchServer, rowsOf, statusOfServer } from '../../endpoints/editor/serverModel'
import type { Server } from '../../endpoints/editor/serverModel'
import ApiNameField from './ApiNameField'
import { OffBadge, OffButton } from './OffSwitch'
import type { OffProps } from './OffSwitch'
import type { RenameProps } from './ApiNameField'
import styles from './Pane.module.css'

const LIVENESS_TONE = { up: 'good', down: 'bad', unknown: 'quiet' } as const

/**
 * A server (the second level of the models tree, admin-tree-2026-11-22.md): its state, its connection (kind, GPU
 * group, URL, key) written to every row of it, router mode, and which models it has. A server of a kind with no
 * model list is a leaf: its one row's own fields (model, limits, parallel) are here too (T3).
 */
const ServerPane: React.FC<{
  api: AdminApi
  server: Server
  rows: readonly BackendRow[]
  saved: readonly BackendRow[]
  /** The names a new row's id must not be (`takenIds`). */
  taken: readonly string[]
  statuses: ReadonlyMap<string, RowStatus>
  disabled: boolean
  keyNeeded: boolean
  groups: { name: string; members: number[] }[]
  describeGroup: (name: string) => string
  onRows: (rows: BackendRow[]) => void
  /** A server of a kind with no model list whose row is saved: the row's name in the API can be changed. */
  rename?: RenameProps
  /** A server of a kind with no model list whose row is saved: the row can be turned off for a time. */
  off?: OffProps
  onRemove: () => void
  onSelectModel: (id: string) => void
}> = ({ api, server, rows, saved, taken, statuses, disabled, keyNeeded, groups, describeGroup, onRows, rename, off, onRemove, onSelectModel }) => {
  const { t } = useTranslation()
  const [notices, setNotices] = useState<{ notices: ServiceChangeNotice[]; before: BackendRow[] }>()
  const [picking, setPicking] = useState(false)
  const members = rowsOf(rows, server)
  const first = members[0]
  const kind = kindOf(SERVICE_KINDS, server.service)
  const status = statusOfServer(rows, server, statuses)
  const problem = problemOfStatus(status)
  const kindLabel = t(`admin.kinds.services.${server.service}.label`, server.service)
  const host = hostOf(first.url) || t('rowEditor.url.empty')
  const idPrefix = `server-${server.key}`
  const common = {
    row: first,
    kind,
    disabled,
    idPrefix,
    onPatch: (patch: Partial<BackendRow>, drop: (keyof BackendRow)[] = []) => onRows(patchServer(rows, server, patch, drop)),
  }
  const noticeText = (notice: ServiceChangeNotice) =>
    notice.kind === 'group_moved' ? t('rowEditor.notice.groupMoved', { from: notice.from, to: notice.to }) : t('rowEditor.notice.fieldsDropped', { fields: notice.fields.join(', ') })

  return (
    <section className={styles.pane} aria-labelledby="pane-title">
      <div className={styles.head}>
        <span className={styles.icon}><KindMark service={server.service} size={20} /></span>
        <div className={styles.titles}>
          <p className={styles.level}>{t('admin.tree.server.level')} · {kindLabel}</p>
          <h3 id="pane-title" className={`${styles.title} ${styles.mono}`}>{host}</h3>
          <div className={styles.facts}>
            <PlaceTag place={placeOf(server.service, status?.reach)} />
            {status ? (
              <State tone={LIVENESS_TONE[status.liveness]} title={status.error ?? undefined}>
                {t(`rowEditor.status.liveness.${status.liveness}`)}
                {status.liveness === 'up' && status.latency_ms !== null && <span> {latencyText(status.latency_ms)}</span>}
              </State>
            ) : (
              <span>{t('rowEditor.status.unsaved')}</span>
            )}
            <OffBadge off={off} />
          </div>
        </div>
        <div className={styles.actions}>
          <OffButton off={off} disabled={disabled} />
          <button type="button" className="ui-outline-action" disabled={disabled} onClick={onRemove}>
            <Trash2 size={14} aria-hidden="true" /> {t('admin.tree.server.remove')}
          </button>
        </div>
      </div>

      {(off?.off || off?.inherited) && <p className={styles.note}>{t('admin.off.rowNote')}</p>}
      {problem && <div className={styles.note}><ProblemNote problem={problem} host={host} kind={kindLabel} /></div>}
      {!problem && status?.liveness === 'down' && status.error && <p className={styles.note}>{status.error}</p>}
      {notices && notices.notices.length > 0 && (
        <div className={`${styles.note} ${styles.noticeLine}`} role="status">
          <Info size={14} aria-hidden="true" />
          <span>{notices.notices.map(noticeText).join(' ')}</span>
          <button type="button" className="ui-outline-action" onClick={() => {
            const before = notices.before
            onRows(rows.map((one) => before.find((was) => was.id !== undefined && was.id === one.id) ?? one))
            setNotices(undefined)
          }}>
            <Undo2 size={14} aria-hidden="true" /> {t('rowEditor.notice.undo')}
          </button>
        </div>
      )}
      <p className={styles.spec}><DocLink service={server.service}>{t('admin.docs.specLink')}</DocLink></p>

      <RowBlock title={t('rowEditor.blocks.connection')}>
        <ConnectionFields {...common} groups={groups} describeGroup={describeGroup} onChangeKind={() => setPicking(true)}
          keyNeeded={keyNeeded} mixedGroup={server.llm && isMixed(rows, server, 'group')} />
      </RowBlock>
      {server.llm ? (
        <>
          {hasField(kind, 'router_mode') && (
            <RowBlock title={t('rowEditor.blocks.operation')}>
              <RouterModeField {...common} />
            </RowBlock>
          )}
          <RowBlock title={t('admin.servers.models.title')}>
            <ServerModels api={api} idPrefix={idPrefix} server={server} rows={rows} saved={saved} taken={taken} kind={kind} disabled={disabled} onRows={onRows} />
            {members.length > 0 ? (
              <ul className={styles.list}>
                {members.map((row, at) => (
                  <li key={row.id ?? at}>
                    <button type="button" className={styles.linkButton} disabled={!row.id} onClick={() => row.id && onSelectModel(row.id)}>
                      <span className="ui-text-ellipsis">{modelName(row) || t('admin.servers.model.noName')}</span>
                    </button>
                    {row.label && row.model && <span className={`ui-text-ellipsis ${styles.muted} ${styles.mono}`}>{row.model}</span>}
                  </li>
                ))}
              </ul>
            ) : (
              <p className={styles.muted}>{t('admin.servers.models.none')}</p>
            )}
          </RowBlock>
        </>
      ) : (
        <>
          {rename && first.id && <ApiNameField key={first.id} id={first.id} idPrefix={idPrefix} disabled={disabled} {...rename} />}
          {hasField(kind, 'model') && (
            <RowBlock title={t('rowEditor.blocks.model')}>
              <ModelFields {...common} />
            </RowBlock>
          )}
          {hasLimitFields(kind) && (
            <RowBlock title={t('rowEditor.blocks.limits')}>
              <LimitFields {...common} />
            </RowBlock>
          )}
          {(hasField(kind, 'max_parallel') || hasField(kind, 'router_mode')) && (
            <RowBlock title={t('rowEditor.blocks.operation')}>
              <OperationFields {...common} />
            </RowBlock>
          )}
        </>
      )}

      {picking && (
        <KindPickerDialog
          title={t('admin.kinds.picker.changeTitle')}
          current={server.service}
          onClose={() => setPicking(false)}
          onPick={(service) => {
            if (service !== server.service) {
              const before = rowsOf(rows, server)
              const done = changeServerKind(rows, server, service)
              onRows(done.rows)
              setNotices({ notices: done.notices, before })
            }
            setPicking(false)
          }}
        />
      )}
    </section>
  )
}

export default ServerPane
