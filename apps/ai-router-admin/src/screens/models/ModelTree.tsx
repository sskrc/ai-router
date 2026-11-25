import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Boxes, ChevronRight, Cpu, Layers } from 'lucide-react'
import { KindMark } from '../../kinds/KindMark'
import type { DisabledAnswer } from '../../api/types'
import type { ModelState, Selection, TreeBundle, TreeGroup } from './modelTree'
import styles from './ModelTree.module.css'

const DOT: Record<ModelState, string> = { loaded: styles.dotLoaded, standby: styles.dotUp, down: styles.dotDown, unknown: styles.dotUnknown }

const Dot: React.FC<{ state: ModelState; label: string }> = ({ state, label }) => <span className={`${styles.dot} ${DOT[state]}`} title={label} aria-label={label} role="img" />

const Toggle: React.FC<{ open: boolean; name: string; onClick: () => void }> = ({ open, name, onClick }) => {
  const { t } = useTranslation()
  const label = t(open ? 'admin.tree.collapse' : 'admin.tree.expand', { name })
  return (
    <button type="button" className={styles.toggle} aria-expanded={open} aria-label={label} title={label} onClick={onClick}>
      <ChevronRight size={14} className={open ? styles.open : undefined} aria-hidden="true" />
    </button>
  )
}

/** The mark of what is turned off for a time (disable-switches-2026-11-25.md). */
const Off: React.FC<{ on: boolean }> = ({ on }) => {
  const { t } = useTranslation()
  return on ? <span className={styles.off}>{t('admin.off.badge')}</span> : null
}

/**
 * The tree of the models screen (admin-tree-2026-11-22.md): GPU group > server (kind · host) > model, and the
 * bundles at the end: bundle > the models it sends to (admin-tree-bundles-2026-11-22.md). A bundle's model is
 * picked as the model itself. Everything starts open; a node is folded by its chevron and picked by its name.
 */
const ModelTree: React.FC<{
  tree: readonly TreeGroup[]
  /** `undefined` while the bundles are not read yet. */
  bundles: readonly TreeBundle[] | undefined
  /** What is turned off for a time; `undefined` where the router has no switch. */
  off?: DisabledAnswer
  selection: Selection | undefined
  onSelect: (selection: Selection) => void
}> = ({ tree, bundles, off, selection, onSelect }) => {
  const { t } = useTranslation()
  const [folded, setFolded] = useState<Set<string>>(() => new Set())
  const fold = (node: string) => setFolded((previous) => {
    const next = new Set(previous)
    if (next.has(node)) next.delete(node)
    else next.add(node)
    return next
  })
  const stateLabel = (state: ModelState) => t(`admin.models.state.${state}`)
  const is = (other: Selection) => JSON.stringify(other) === JSON.stringify(selection)
  const rowOff = (id: string | undefined) => id !== undefined && id !== '' && (off?.rows.includes(id) ?? false)

  return (
    <nav className={styles.tree} aria-label={t('admin.tree.label')}>
      <ul className={styles.level}>
        {tree.map((group) => {
          const groupNode = `g:${group.name}`
          const groupOpen = !folded.has(groupNode)
          const groupSelection: Selection = { kind: 'group', group: group.name }
          return (
            <li key={groupNode}>
              <div className={`${styles.row} ${is(groupSelection) ? styles.selected : ''}`}>
                <Toggle open={groupOpen} name={group.name} onClick={() => fold(groupNode)} />
                <button type="button" className={styles.pick} aria-current={is(groupSelection) ? 'true' : undefined} onClick={() => onSelect(groupSelection)}>
                  <Cpu size={15} className={styles.groupIcon} aria-hidden="true" />
                  <span className={`ui-text-ellipsis ${styles.groupName}`}>{group.name || '-'}</span>
                  <Off on={off?.groups.includes(group.name) ?? false} />
                  <span className={styles.count}>{group.servers.length}</span>
                </button>
              </div>
              {groupOpen && (
                <ul className={styles.level}>
                  {group.servers.map((server) => {
                    const serverOpen = !folded.has(server.node)
                    const serverSelection: Selection = { kind: 'server', group: group.name, server: server.server.key }
                    const kindLabel = t(`admin.kinds.services.${server.service}.label`, server.service)
                    return (
                      <li key={server.node}>
                        <div className={`${styles.row} ${styles.indent1} ${is(serverSelection) ? styles.selected : ''}`}>
                          {server.server.llm ? <Toggle open={serverOpen} name={kindLabel} onClick={() => fold(server.node)} /> : <span className={styles.spacer} />}
                          <button type="button" className={styles.pick} aria-current={is(serverSelection) ? 'true' : undefined} onClick={() => onSelect(serverSelection)}>
                            <KindMark service={server.service} size={15} />
                            <span className={styles.serverName}>
                              <span className="ui-text-ellipsis">{kindLabel}</span>
                              <span className={`ui-text-ellipsis ${styles.host}`}>{server.host || '-'}</span>
                            </span>
                            {!server.server.llm && <Off on={rowOff(server.server.key)} />}
                            <Dot state={server.state} label={stateLabel(server.state)} />
                          </button>
                        </div>
                        {server.server.llm && serverOpen && (
                          <ul className={styles.level}>
                            {server.models.map((model) => {
                              const modelSelection: Selection = { kind: 'model', id: model.id }
                              return (
                                <li key={model.id || model.index}>
                                  <div className={`${styles.row} ${styles.indent2} ${is(modelSelection) ? styles.selected : ''}`}>
                                    {/* The chevron's column, as on a leaf server: each level steps in by the same width. */}
                                    <span className={styles.spacer} />
                                    <button type="button" className={styles.pick} disabled={!model.id} aria-current={is(modelSelection) ? 'true' : undefined} onClick={() => onSelect(modelSelection)}>
                                      <Dot state={model.state} label={stateLabel(model.state)} />
                                      <span className="ui-text-ellipsis">{model.name}</span>
                                      <Off on={rowOff(model.id)} />
                                    </button>
                                  </div>
                                </li>
                              )
                            })}
                            {server.models.length === 0 && <li className={`${styles.none} ${styles.indent2}`}>{t('admin.servers.models.none')}</li>}
                          </ul>
                        )}
                      </li>
                    )
                  })}
                </ul>
              )}
            </li>
          )
        })}
        {tree.length === 0 && <li className={styles.none}>{t('admin.tree.empty')}</li>}
        {bundles !== undefined && (
          <li className={styles.bundles}>
            <div className={`${styles.row} ${is({ kind: 'bundles' }) ? styles.selected : ''}`}>
              <Toggle open={!folded.has('bundles')} name={t('admin.tree.bundles')} onClick={() => fold('bundles')} />
              <button type="button" className={styles.pick} aria-current={is({ kind: 'bundles' }) ? 'true' : undefined} onClick={() => onSelect({ kind: 'bundles' })}>
                <Layers size={15} className={styles.groupIcon} aria-hidden="true" />
                <span className={`ui-text-ellipsis ${styles.groupName}`}>{t('admin.tree.bundles')}</span>
                <span className={styles.count}>{bundles.length}</span>
              </button>
            </div>
            {!folded.has('bundles') && (
              <ul className={styles.level}>
                {bundles.map((bundle) => {
                  const bundleNode = `b:${bundle.id}`
                  const bundleOpen = !folded.has(bundleNode)
                  const bundleSelection: Selection = { kind: 'bundle', id: bundle.id }
                  return (
                    <li key={bundleNode}>
                      <div className={`${styles.row} ${styles.indent1} ${is(bundleSelection) ? styles.selected : ''}`}>
                        <Toggle open={bundleOpen} name={bundle.name} onClick={() => fold(bundleNode)} />
                        <button type="button" className={styles.pick} aria-current={is(bundleSelection) ? 'true' : undefined} onClick={() => onSelect(bundleSelection)}>
                          <Boxes size={15} className={styles.groupIcon} aria-hidden="true" />
                          <span className={`ui-text-ellipsis ${styles.bundleName}`}>{bundle.name}</span>
                          <Off on={off?.bundles.includes(bundle.id) ?? false} />
                          <span className={styles.count}>{bundle.members.length}</span>
                        </button>
                      </div>
                      {bundleOpen && (
                        <ul className={styles.level}>
                          {bundle.members.map((member) => {
                            const modelSelection: Selection = { kind: 'model', id: member.id }
                            const label = member.missing ? t('admin.tree.bundle.missing', { id: member.id }) : member.name
                            return (
                              <li key={member.id}>
                                <div className={`${styles.row} ${styles.indent2}`}>
                                  <span className={styles.spacer} />
                                  <button type="button" className={styles.pick} disabled={member.missing} onClick={() => onSelect(modelSelection)}>
                                    <Dot state={member.state} label={stateLabel(member.state)} />
                                    <span className={styles.serverName}>
                                      <span className="ui-text-ellipsis">{label}</span>
                                      {member.host && <span className={`ui-text-ellipsis ${styles.host}`}>{member.host}</span>}
                                    </span>
                                    <Off on={rowOff(member.id)} />
                                  </button>
                                </div>
                              </li>
                            )
                          })}
                        </ul>
                      )}
                    </li>
                  )
                })}
                {bundles.length === 0 && <li className={`${styles.none} ${styles.indent1}`}>{t('admin.bundles.empty')}</li>}
              </ul>
            )}
          </li>
        )}
      </ul>
    </nav>
  )
}

export default ModelTree
