import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Cpu, Plus } from 'lucide-react'
import { isImeComposing } from '../../../components/ime'
import RowField from '../../../components/RowField'
import { KindMark } from '../../../kinds/KindMark'
import RowBlock from '../../endpoints/editor/RowBlock'
import { State } from '../../endpoints/editor/StateDot'
import type { TreeGroup, ModelState } from '../modelTree'
import { OffBadge, OffButton } from './OffSwitch'
import type { OffProps } from './OffSwitch'
import styles from './Pane.module.css'

const TONE: Record<ModelState, 'good' | 'bad' | 'quiet'> = { loaded: 'good', standby: 'good', down: 'bad', unknown: 'quiet' }
const STATE_KEY: Record<ModelState, string> = { loaded: 'rowEditor.status.liveness.up', standby: 'rowEditor.status.liveness.up', down: 'rowEditor.status.liveness.down', unknown: 'rowEditor.status.liveness.unknown' }

/**
 * A GPU group (the top of the models tree, admin-tree-2026-11-22.md): its servers, renaming it (every row in it
 * takes the new name), adding a server to it, and turning it off for a time (disable-switches-2026-11-25.md). A group
 * that is off is not renamed: the rename is a new table, and the router drops the old name's switch with it.
 */
const GroupPane: React.FC<{
  group: TreeGroup
  /** Names already used by other groups: renaming into one would merge them, so it is not offered. */
  others: readonly string[]
  disabled: boolean
  /** Turning the group off for a time; `undefined` where the router has no switch. */
  off?: OffProps
  onRename: (to: string) => void
  onAdd: () => void
  onSelectServer: (key: string) => void
}> = ({ group, others, disabled, off, onRename, onAdd, onSelectServer }) => {
  const { t } = useTranslation()
  const [name, setName] = useState(group.name)
  const trimmed = name.trim()
  const taken = trimmed !== group.name && others.includes(trimmed)
  const renameBlocked = off?.off === true
  const canRename = !disabled && !renameBlocked && trimmed !== '' && trimmed !== group.name && !taken
  const models = group.servers.reduce((sum, server) => sum + server.models.length, 0)

  return (
    <section className={styles.pane} aria-labelledby="pane-title">
      <div className={styles.head}>
        <span className={styles.icon}><Cpu size={20} aria-hidden="true" /></span>
        <div className={styles.titles}>
          <p className={styles.level}>{t('admin.tree.group.level')}</p>
          <h3 id="pane-title" className={`${styles.title} ${styles.mono}`}>{group.name || '-'}</h3>
          <div className={styles.facts}>
            <span>{t('admin.tree.group.summary', { servers: group.servers.length, models })}</span>
            <OffBadge off={off} />
          </div>
        </div>
        <div className={styles.actions}>
          <OffButton off={off} disabled={disabled} />
          <button type="button" className="ui-primary-action" disabled={disabled} onClick={onAdd}>
            <Plus size={14} aria-hidden="true" /> {t('admin.tree.group.add')}
          </button>
        </div>
      </div>

      {off?.off && <p className={styles.note}>{t('admin.off.groupNote')}</p>}

      <RowBlock title={t('admin.tree.group.servers')}>
        <div className={styles.tableWrap}>
          <table className={styles.table}>
            <thead>
              <tr>
                <th>{t('admin.tree.cols.kind')}</th>
                <th>{t('admin.tree.cols.address')}</th>
                <th>{t('admin.tree.cols.state')}</th>
                <th>{t('admin.tree.cols.models')}</th>
              </tr>
            </thead>
            <tbody>
              {group.servers.map((server) => (
                <tr key={server.node}>
                  <td>
                    <button type="button" className={styles.linkButton} onClick={() => onSelectServer(server.server.key)}>
                      <KindMark service={server.service} size={16} />
                      <span>{t(`admin.kinds.services.${server.service}.label`, server.service)}</span>
                    </button>
                  </td>
                  <td className={styles.mono}>{server.host || '-'}</td>
                  <td><State tone={TONE[server.state]}>{t(STATE_KEY[server.state])}</State></td>
                  <td>{server.server.llm ? server.models.length : '-'}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </RowBlock>

      <RowBlock title={t('admin.tree.group.rename')}>
        <RowField wide label={t('admin.tree.group.name')} htmlFor="group-name" hint={renameBlocked ? t('admin.off.renameWhileOff') : taken ? t('admin.tree.group.taken') : t('admin.tree.group.nameHint')}>
          <div className={styles.rename}>
            <input id="group-name" type="text" className="ui-input" value={name} disabled={disabled || renameBlocked} autoComplete="off"
              onChange={(event) => setName(event.target.value)}
              onKeyDown={(event) => { if (event.key === 'Enter' && !isImeComposing(event) && canRename) onRename(trimmed) }} />
            <button type="button" className="ui-secondary-action" disabled={!canRename} onClick={() => onRename(trimmed)}>{t('admin.tree.group.apply')}</button>
          </div>
        </RowField>
      </RowBlock>
    </section>
  )
}

export default GroupPane
