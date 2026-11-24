import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { ArrowLeft, ArrowRight, LoaderCircle, Plus } from 'lucide-react'
import type { AiEndpoint } from '@sskrc/ai-router-types/aiSettings'
import { AdminApiError } from '../../api/client'
import type { AdminApi } from '../../api/client'
import type { DiscoverRequest } from '../../api/types'
import Dialog from '../../components/Dialog'
import ErrorNote from '../../components/ErrorNote'
import { isImeComposing } from '../../components/ime'
import RowField from '../../components/RowField'
import SelectMenu from '../../components/SelectMenu'
import type { SelectMenuOption } from '../../components/SelectMenu'
import { KindMark } from '../../kinds/KindMark'
import { groupsOf } from '../endpoints/editor/endpointRows'
import GroupPicker from '../endpoints/editor/GroupPicker'
import { SERVICE_KINDS, kindOf } from '../endpoints/editor/kinds'
import ModelChecklist, { DiscoverFailure, RouterModeNotice } from '../endpoints/editor/ModelChecklist'
import { idMaker, isDiscoverable, isLlm, isLocalAddress, keyHintKey, modelItems, newServerRows, suggestedGroup } from '../endpoints/editor/serverModel'
import { useDiscover } from '../endpoints/editor/useDiscover'
import styles from './AddModelWizard.module.css'

type Step = 'address' | 'models' | 'gpu'

const AUTO = 'auto'

/**
 * Adding a model in three steps: (1) the address, and the key if there is one: AI-Router asks the server and says which
 * kind it is (the kind can be set by hand where it guessed wrong, or where the kind has no list of models); (2) the
 * models of the server, checked; (3) the GPU, picked from the ones that exist or named. "Add" saves at once.
 */
const AddModelWizard: React.FC<{
  api: AdminApi
  rows: readonly AiEndpoint[]
  /** The names a new row's id must not be (`takenIds`). */
  taken: readonly string[]
  /** The kind the docs' "add this kind" asked for. */
  initialKind?: string
  /** The GPU group the tree's "add to this group" asked for. */
  initialGroup?: string
  onAdd: (added: AiEndpoint[]) => Promise<AdminApiError | undefined>
  onClose: () => void
}> = ({ api, rows, taken, initialKind, initialGroup, onAdd, onClose }) => {
  const { t } = useTranslation()
  const discover = useDiscover(api)
  const [step, setStep] = useState<Step>('address')
  const [url, setUrl] = useState('')
  const [key, setKey] = useState('')
  const [choice, setChoice] = useState<string>(initialKind ?? AUTO)
  const [service, setService] = useState<string>()
  const [selected, setSelected] = useState<Set<string>>(() => new Set())
  const [typed, setTyped] = useState<string[]>([])
  const [pickedGroup, setPickedGroup] = useState<string | undefined>(initialGroup)
  const [error, setError] = useState<AdminApiError>()
  const [busy, setBusy] = useState(false)

  const groups = groupsOf(rows as AiEndpoint[])
  const describeGroup = (name: string) => rows.filter((row) => row.group.trim() === name).map((row) => row.label || row.model || t(`admin.kinds.services.${row.service}.label`, row.service)).slice(0, 3).join('・')
  const kind = service ? kindOf(SERVICE_KINDS, service) : undefined
  const answer = discover.state.phase === 'done' ? discover.state.answer : undefined
  const local = isLocalAddress(url)
  const group = pickedGroup ?? suggestedGroup(kind, url, groups)
  const items = modelItems(answer?.models ?? [], [], typed)
  const chosen = [...selected].filter((id) => items.some((item) => item.id === id))
  const kindOptions: SelectMenuOption[] = [
    { value: AUTO, label: t('admin.models.wizard.auto'), meta: t('admin.models.wizard.autoMeta') },
    ...SERVICE_KINDS.map((one) => ({ value: one.service, label: t(`admin.kinds.services.${one.service}.label`, one.service), meta: t(`admin.kinds.services.${one.service}.meta`, '') })),
  ]
  const hasList = service !== undefined && isLlm(service)
  const advised = answer?.router_mode === true

  const ask = () => {
    if (!url.trim()) return
    setError(undefined)
    setSelected(new Set())
    setTyped([])
    if (choice !== AUTO && !isDiscoverable(choice)) {
      // A kind that has no list of models: the model is the server's own.
      setService(choice)
      setStep('gpu')
      return
    }
    discover.run({ ...(choice === AUTO ? {} : { service: choice as NonNullable<DiscoverRequest['service']> }), url: url.trim(), ...(key ? { api_key: key } : {}) })
  }
  // The answer of the server moves the wizard on by itself: its kind is known, its models are to check.
  const [seen, setSeen] = useState<unknown>()
  if (answer && answer !== seen) {
    setSeen(answer)
    setService(answer.service ?? (choice === AUTO ? undefined : choice))
    setStep('models')
  }
  const typeIn = () => {
    // The list could not be fetched: the models are typed, for the kind picked by hand.
    if (choice === AUTO) return
    setService(choice)
    setStep('models')
  }

  const add = async () => {
    if (!service) return
    const common: AiEndpoint = { service, url: url.trim(), group: group.trim() || (kind?.default_group ?? 'gpu1') }
    if (key) common.api_key = key
    if (advised && kind?.fields.includes('router_mode')) common.router_mode = true
    // The id is the row's name in the API: the model's, or the kind's (readable-row-ids-2026-11-24.md).
    const newId = idMaker(taken, common.group)
    const added = isLlm(service) ? newServerRows(common, chosen, newId) : [{ ...common, id: newId(service) }]
    setBusy(true)
    setError(await onAdd(added))
    setBusy(false)
  }

  const stepNumber = step === 'address' ? 1 : step === 'models' ? 2 : 3
  const canNext = step === 'address' ? Boolean(url.trim()) && discover.state.phase !== 'loading' : step === 'models' ? chosen.length > 0 : true
  const back = () => {
    setError(undefined)
    if (step === 'gpu') setStep(hasList ? 'models' : 'address')
    else setStep('address')
    if (step !== 'gpu') discover.reset()
    if (step !== 'gpu') setSeen(undefined)
  }

  return (
    <Dialog
      wide
      busy={busy}
      title={t('admin.models.wizard.title')}
      onClose={onClose}
      footer={(
        <>
          {step !== 'address' && (
            <button type="button" className="ui-secondary-action" disabled={busy} onClick={back}>
              <ArrowLeft size={16} aria-hidden="true" /> {t('admin.models.wizard.back')}
            </button>
          )}
          <button type="button" className="ui-secondary-action" disabled={busy} onClick={onClose}>{t('admin.common.cancel')}</button>
          {step === 'address' && (
            <button type="button" className="ui-primary-action" disabled={!canNext} aria-busy={discover.state.phase === 'loading'} onClick={ask}>
              {discover.state.phase === 'loading' ? <LoaderCircle size={16} className={styles.spin} aria-hidden="true" /> : <ArrowRight size={16} aria-hidden="true" />} {t('admin.models.wizard.next')}
            </button>
          )}
          {step === 'models' && (
            <button type="button" className="ui-primary-action" disabled={!canNext} onClick={() => setStep('gpu')}>
              <ArrowRight size={16} aria-hidden="true" /> {t('admin.models.wizard.next')}
            </button>
          )}
          {step === 'gpu' && (
            <button type="button" className="ui-primary-action" disabled={busy || (hasList && chosen.length === 0)} aria-busy={busy} onClick={() => void add()}>
              <Plus size={16} aria-hidden="true" /> {t('admin.models.wizard.add', { count: hasList ? chosen.length : 1 })}
            </button>
          )}
        </>
      )}
    >
      <div className={styles.form}>
        <ol className={styles.steps} aria-label={t('admin.models.wizard.steps')}>
          {(['address', 'models', 'gpu'] as const).map((name, index) => (
            <li key={name} className={`${styles.step} ${stepNumber === index + 1 ? styles.stepNow : ''}`} aria-current={stepNumber === index + 1 ? 'step' : undefined}>
              <span className={styles.stepNumber}>{index + 1}</span> {t(`admin.models.wizard.steps_${name}`)}
            </li>
          ))}
        </ol>

        {step === 'address' && (
          <div className={styles.fields}>
            <p className={styles.lead}>{t('admin.models.wizard.addressLead')}</p>
            <RowField wide label={t('rowEditor.fields.url')} htmlFor="wizard-url" hint={t(local ? 'admin.models.wizard.urlHintLocal' : 'admin.models.wizard.urlHint')}>
              <input id="wizard-url" type="text" className="ui-input" value={url} placeholder="http://127.0.0.1:11434" autoComplete="off"
                onChange={(event) => { setUrl(event.target.value); discover.reset(); setSeen(undefined) }}
                onKeyDown={(event) => { if (event.key === 'Enter' && !isImeComposing(event)) { event.preventDefault(); ask() } }} />
            </RowField>
            <RowField wide label={t('rowEditor.fields.apiKey')} htmlFor="wizard-key" hint={t(choice === AUTO ? 'rowEditor.apiKey.hint' : keyHintKey(choice, url))}>
              <input id="wizard-key" type="password" autoComplete="off" className="ui-input" value={key} placeholder={t('rowEditor.apiKey.placeholder')}
                onChange={(event) => { setKey(event.target.value); discover.reset(); setSeen(undefined) }}
                onKeyDown={(event) => { if (event.key === 'Enter' && !isImeComposing(event)) { event.preventDefault(); ask() } }} />
            </RowField>
            <RowField wide label={t('admin.models.wizard.kind')} htmlFor="wizard-kind" hint={t('admin.models.wizard.kindHint')}>
              <SelectMenu id="wizard-kind" value={choice} options={kindOptions} onChange={(value) => { setChoice(value); discover.reset(); setSeen(undefined) }} />
            </RowField>
            {discover.state.phase === 'loading' && <p role="status" className={styles.lead}>{t('admin.models.wizard.asking')}</p>}
            {discover.state.phase === 'failed' && (
              <>
                <DiscoverFailure error={discover.state.error} />
                {choice !== AUTO ? (
                  <div><button type="button" className="ui-outline-action" onClick={typeIn}>{t('admin.models.wizard.typeIn')}</button></div>
                ) : (
                  <p className={styles.lead}>{t('admin.models.wizard.pickKind')}</p>
                )}
              </>
            )}
          </div>
        )}

        {step === 'models' && (
          <div className={styles.fields}>
            <p className={styles.found}>
              {service && <KindMark service={service} size={16} />}
              {t('admin.models.wizard.found', { kind: service ? t(`admin.kinds.services.${service}.label`, service) : '' })}
            </p>
            {answer?.router_mode === true && <RouterModeNotice note={answer.note} />}
            {answer && answer.router_mode !== true && answer.note && <div className="ui-field-hint">{answer.note}</div>}
            {answer && answer.models.length === 0 && <div className="ui-field-hint">{t('admin.servers.discover.empty')}</div>}
            <ModelChecklist idPrefix="wizard-list" items={items} selected={selected} onChange={setSelected}
              onType={(ids) => { setTyped((previous) => [...previous, ...ids]); setSelected((previous) => new Set([...previous, ...ids])) }} />
          </div>
        )}

        {step === 'gpu' && (
          <div className={styles.fields}>
            <p className={styles.lead}>{t('admin.models.wizard.gpuLead')}</p>
            <RowField wide label={t('rowEditor.fields.group')} htmlFor="wizard-gpu" hint={t('rowEditor.group.hint')}>
              <GroupPicker id="wizard-gpu" value={group} groups={groups} describe={describeGroup} disabled={false} onChange={setPickedGroup} />
            </RowField>
          </div>
        )}
        {error && <ErrorNote error={error} />}
      </div>
    </Dialog>
  )
}

export default AddModelWizard
