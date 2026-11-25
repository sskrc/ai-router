import { useTranslation } from 'react-i18next'
import { Pause, Play } from 'lucide-react'
import { State } from '../../endpoints/editor/StateDot'

/**
 * A GPU group, a row or a bundle turned off for a time (disable-switches-2026-11-25.md): what the pane says of it
 * and how it is turned off or on. `undefined` where it cannot be: a router without the switch, a row not saved yet.
 */
export interface OffProps {
  /** Turned off itself. */
  off: boolean
  /** Off with its GPU group (a row): it takes no work, though it is not off itself. */
  inherited?: boolean
  busy: boolean
  onToggle: (off: boolean) => void
}

/** The mark in a pane's facts: off itself, or with its group. */
export const OffBadge: React.FC<{ off: OffProps | undefined }> = ({ off }) => {
  const { t } = useTranslation()
  if (!off) return null
  if (off.off) return <State tone="bad">{t('admin.off.badge')}</State>
  if (off.inherited) return <State tone="bad">{t('admin.off.groupOff')}</State>
  return null
}

/** The button in a pane's actions. */
export const OffButton: React.FC<{ off: OffProps | undefined; disabled?: boolean }> = ({ off, disabled }) => {
  const { t } = useTranslation()
  if (!off) return null
  return (
    <button type="button" className="ui-outline-action" disabled={disabled || off.busy} aria-pressed={off.off} onClick={() => off.onToggle(!off.off)}>
      {off.off ? <Play size={14} aria-hidden="true" /> : <Pause size={14} aria-hidden="true" />} {t(off.off ? 'admin.off.enable' : 'admin.off.disable')}
    </button>
  )
}
