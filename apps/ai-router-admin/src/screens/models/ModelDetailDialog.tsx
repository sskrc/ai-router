import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Save } from 'lucide-react'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import { AdminApiError } from '../../api/client'
import type { AdminApi } from '../../api/client'
import type { RowStatus } from '../../api/types'
import Dialog from '../../components/Dialog'
import ErrorNote from '../../components/ErrorNote'
import ProblemNote from '../../components/ProblemNote'
import { problemOfStatus } from '../../components/problem'
import { KindPickerDialog } from '../../kinds/KindPicker'
import { groupsOf, hostOf, rowName } from '../endpoints/editor/endpointRows'
import type { ServiceChangeNotice } from '../endpoints/editor/endpointRows'
import ServerCard from '../endpoints/editor/ServerCard'
import UnloadDialog from '../endpoints/editor/UnloadDialog'
import { SERVICE_KINDS, kindOf } from '../endpoints/editor/kinds'
import { changeServerKind, modelName, rowsOf, serverLabel, serversNeedingKey, serversOf, statusOfServer } from '../endpoints/editor/serverModel'
import { isChanged, statusesById } from '../endpoints/endpointsDraft'
import styles from './ModelDetailDialog.module.css'

/**
 * The details of a model: the server it runs on (its address, key, GPU and the models of that server) as the editor of a
 * server draws it. The edits are a draft until "Save", which saves them at once (the screen's one save); nothing else is
 * to press. Removing the server is asked of the screen, which saves it at once and offers the undo.
 */
const ModelDetailDialog: React.FC<{
  api: AdminApi
  /** The table as the router has it. */
  saved: readonly AiEndpoint[]
  /** The id of the row that was opened: its server is the one shown. */
  rowId: string
  statuses: readonly RowStatus[]
  onSave: (next: AiEndpoint[]) => Promise<AdminApiError | undefined>
  onRemoveServer: (rows: AiEndpoint[]) => void
  onClose: () => void
}> = ({ api, saved, rowId, statuses, onSave, onRemoveServer, onClose }) => {
  const { t } = useTranslation()
  const [rows, setRows] = useState<AiEndpoint[]>(() => [...saved])
  const [openModels, setOpenModels] = useState<Set<string>>(() => new Set())
  const [notices, setNotices] = useState<{ notices: ServiceChangeNotice[]; before: AiEndpoint[] }>()
  const [picking, setPicking] = useState(false)
  const [unloading, setUnloading] = useState<AiEndpoint>()
  const [error, setError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)

  const servers = serversOf(rows)
  const server = servers.find((one) => one.indices.some((index) => rows[index].id === rowId))
  const byId = statusesById(statuses)
  const changed = isChanged(rows, saved)
  const needKey = serversNeedingKey(rows, servers, saved)
  const groups = groupsOf(rows)
  const kindLabel = (service: string) => t(`admin.kinds.services.${service}.label`, service)
  const describeGroup = (name: string) => servers.flatMap((one) => (rows[one.indices[0]].group.trim() === name ? [serverLabel(rows[one.indices[0]], kindLabel(one.service))] : [])).join('・')

  if (!server) {
    // The server is gone from the draft (its last model was unchecked): nothing to show.
    return null
  }
  const members = rowsOf(rows, server)
  const first = members[0]
  const status = statusOfServer(rows, server, byId)
  const problem = problemOfStatus(status)

  const save = async () => {
    setBusy(true)
    setError(undefined)
    setError(await onSave(rows))
    setBusy(false)
  }

  return (
    <Dialog
      wide
      busy={busy}
      title={t('admin.models.detail.title', { name: modelName(first) || rowName(first, kindLabel(first.service)) })}
      onClose={onClose}
      footer={(
        <>
          <button type="button" className="ui-secondary-action" disabled={busy} onClick={onClose}>{t('admin.common.close')}</button>
          <button type="button" className="ui-primary-action" disabled={!changed || busy || needKey.size > 0} aria-busy={busy} onClick={() => void save()}>
            <Save size={16} aria-hidden="true" /> {t('admin.models.detail.save')}
          </button>
        </>
      )}
    >
      <div className={styles.body}>
        {problem && <ProblemNote problem={problem} host={hostOf(first.url)} kind={kindLabel(first.service)} model={first.model ?? ''} />}
        {needKey.size > 0 && <p className={styles.hint}>{t('admin.servers.keyNeededBar')}</p>}
        <ServerCard
          api={api}
          idPrefix="model-detail"
          server={server}
          rows={rows}
          saved={saved}
          kind={kindOf(SERVICE_KINDS, server.service)}
          statuses={byId}
          disabled={busy}
          open
          openModels={openModels}
          onToggleModel={(key) => setOpenModels((previous) => { const next = new Set(previous); if (next.has(key)) next.delete(key); else next.add(key); return next })}
          onRows={setRows}
          onRemove={() => onRemoveServer(members)}
          onChangeKind={() => setPicking(true)}
          onUnload={setUnloading}
          notices={notices?.notices ?? []}
          onUndo={() => {
            const before = notices?.before ?? []
            setRows(rows.map((one) => before.find((was) => was.id !== undefined && was.id === one.id) ?? one))
            setNotices(undefined)
          }}
          keyNeeded={needKey.has(server.key)}
          groups={groups}
          describeGroup={describeGroup}
        />
        {error && <ErrorNote error={error} />}
      </div>

      {picking && (
        <KindPickerDialog
          title={t('admin.kinds.picker.changeTitle')}
          current={server.service}
          onClose={() => setPicking(false)}
          onPick={(service) => {
            if (service !== server.service) {
              const before = rowsOf(rows, server)
              const done = changeServerKind(rows, server, service)
              setRows(done.rows)
              setNotices({ notices: done.notices, before })
            }
            setPicking(false)
          }}
        />
      )}
      {unloading?.id && (
        <UnloadDialog api={api} rowId={unloading.id} name={modelName(unloading) || rowName(unloading, kindLabel(unloading.service))} onClose={() => setUnloading(undefined)} />
      )}
    </Dialog>
  )
}

export default ModelDetailDialog
